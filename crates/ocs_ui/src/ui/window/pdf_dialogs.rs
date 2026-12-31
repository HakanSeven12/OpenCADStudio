//! PDF dialogs: Attach PDF Underlay (pages, path type, insertion, scale,
//! rotation), Underlay Layers, PDF Import Settings and Import PDF, built
//! from cards, segmented choices and toggle chips; the point cloud Attach
//! and Color Map dialogs share them.

mod cloud_color_map;
mod cloud_section;
mod image_adjust;
mod view_background;

use std::fmt;

use iced::widget::{
    Space, button, checkbox, column, combo_box, container, image, pick_list, row, scrollable, text,
    text_input,
};
use iced::{Background, Border, Element, Fill, Length, Theme};

use crate::ui::message::Message;
use crate::io::xref_model::Pathtype;
use crate::modules::insert::pdf_import::{ImportLayers, PdfImportSettings};
use crate::t;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, field_style};

pub use cloud_color_map::*;
pub use cloud_section::*;
pub use image_adjust::*;
pub use view_background::*;

/// One edit in any of the PDF dialogs.
#[derive(Debug, Clone)]
pub enum PdfDialogMsg {
    // Attach
    AttachName(String),
    AttachBrowse,
    AttachPage(usize),
    /// DGN conversion units: sub (true) or master.
    AttachSubUnits(bool),
    AttachPathType(PathTypeChoice),
    AttachGeoPdfAuto(bool),
    AttachInsertOnScreen(bool),
    AttachInsert(usize, String),
    AttachScaleOnScreen(bool),
    AttachScale(String),
    AttachRotationOnScreen(bool),
    AttachRotation(String),
    AttachDetails(bool),
    AttachOk,
    /// A PDF, DWF or DGN file read off the UI thread for the Attach window:
    /// the underlay type, the file, and what the read found.
    AttachRead(
        document::entities::UnderlayType,
        String,
        std::sync::Arc<UnderlayAttachRead>,
    ),
    /// A file chosen in the Attach window's name list, read off the UI
    /// thread: the file, and what the read found.
    AttachNameRead(String, std::sync::Arc<UnderlayAttachRead>),
    /// The GeoPDF check of the Attach window, run off the UI thread: the
    /// file, the pages checked, and whether every one has a placement.
    AttachGeoChecked(String, Vec<String>, bool),
    /// PDF pages placed by their geospatial data off the UI thread: the
    /// tab the attach was started for, that document's generation, and the
    /// pages with their placements.
    AttachPlaced(u64, u64, Box<PlacedPdfPages>),
    /// OK's GeoPDF placement, read off the UI thread: the file, the pages,
    /// and the placed underlays (None: a page has no placement here).
    AttachOkChecked(
        String,
        Vec<String>,
        Option<Vec<(String, document::EntityType)>>,
    ),
    // Attach Point Cloud
    CloudBrowse,
    CloudPathType(PathTypeChoice),
    CloudInsertOnScreen(bool),
    CloudInsert(usize, String),
    CloudScaleOnScreen(bool),
    CloudScale(String),
    CloudRotationOnScreen(bool),
    CloudRotation(String),
    CloudLock(bool),
    CloudZoom(bool),
    CloudGeoreferenced(bool),
    CloudScaled(bool),
    /// The combined factor, typed over.
    CloudFactor(String),
    /// The point that stays in place when the plan is scaled: E or N.
    CloudFixed(usize, String),
    CloudOk,
    /// A point cloud read off the UI thread for the Attach Point Cloud
    /// window: the file, and the cloud (None: no scan could be read).
    CloudRead(
        std::path::PathBuf,
        Option<std::sync::Arc<crate::scene::model::point_cloud::CloudPoints>>,
    ),
    /// A point cloud read off the UI thread for the -POINTCLOUDATTACH file
    /// name prompt: the tab, the file, and whether a scan could be read.
    CloudPromptRead(u64, std::path::PathBuf, bool),
    /// A point cloud read off the UI thread for its attach: the tab it was
    /// started for, that document's generation, the undo label and the
    /// placement, and the cloud (None: no scan could be read).
    CloudAttachRead(
        u64,
        u64,
        Box<(
            String,
            crate::modules::insert::pc_attach::PointCloudPlacement,
        )>,
        Option<std::sync::Arc<crate::scene::model::point_cloud::CloudPoints>>,
    ),
    // Point Cloud Color Map
    /// Elevation tab (else intensity).
    MapTab(bool),
    MapScheme(String),
    MapCount(usize),
    MapEven,
    MapReverse,
    MapGradient(bool),
    MapNew,
    MapDelete,
    MapRename,
    MapNameInput(String),
    MapNameOk,
    MapNameCancel,
    MapMax(String),
    MapMin(String),
    MapInterval(String),
    MapExtents(bool),
    MapOutOfRange(OutOfRange),
    MapCurrent(bool),
    MapApply,
    MapOk,
    // Extract Section Lines from Point Cloud
    SecPerimeter(bool),
    SecMaxPoints(String),
    SecLayer(String),
    SecColor(LineColor),
    SecPolylines(bool),
    SecWidth(String),
    SecMinLength(String),
    SecConnect(String),
    SecAngle(String),
    /// Measure the connect tolerance (else the minimum length) on screen.
    SecPick(bool),
    SecPreview(bool),
    SecCreate,
    // Underlay Layers
    LayersUnderlay(String),
    LayersSearch(String),
    LayersToggle(String),
    LayersOk,
    // Import settings (the settings dialog and the Import PDF dialog)
    Vector(bool),
    Fills(bool),
    Text(bool),
    Raster(bool),
    EmbedImages(bool),
    Layers(ImportLayers),
    AsBlock(bool),
    Join(bool),
    Hatches(bool),
    Lineweights(bool),
    Linetypes(bool),
    SettingsOk,
    // Text to MText Settings (TXT2MTXT)
    T2mCombine(bool),
    /// Keep the selection order (else top-down).
    T2mSelectOrder(bool),
    T2mWrap(bool),
    T2mUniform(bool),
    T2mOk,
    // Property Settings (MATCHPROP Settings): flip one MATCHMODE bit, all
    // on, all off, apply.
    MpToggle(u32),
    MpAll,
    MpNone,
    MpOk,
    // Import PDF
    ImportBrowse,
    ImportPage(usize),
    ImportPageText(String),
    /// The sharp preview of a page, rendered off the UI thread: the file,
    /// the page (0-based) and the image.
    ImportSharp(String, usize, Option<image::Handle>),
    ImportInsertOnScreen(bool),
    ImportScale(String),
    ImportRotation(RotationChoice),
    ImportOk,
    /// A PDF read off the UI thread for the Import PDF window: the read's
    /// ticket, the file, and what the read found.
    ImportRead(
        crate::ui::window::import_dialogs::ReadTicket,
        String,
        std::sync::Arc<PdfImportFileRead>,
    ),
    /// The file named at the -PDFIMPORT prompt, read off the UI thread: the
    /// tab of the command, the file, and what the read found.
    ImportPromptRead(
        u64,
        String,
        crate::modules::insert::pdf_import::PdfPromptRead,
    ),
    /// A PDF import converted off the UI thread: the tab it was started
    /// for, that document's generation, the import, and the conversion.
    ImportConverted(
        u64,
        u64,
        Box<crate::modules::insert::pdf_import::PdfImportJob>,
        Box<crate::modules::insert::pdf_import::PdfConverted>,
    ),
    Options,
    Help(&'static str),
    // View background
    BgKind(BgKind),
    /// Open the colour window for a slot: 0 solid, 1 top, 2 middle, 3 bottom.
    BgPickColor(u8),
    BgColor(u8, [u8; 3]),
    BgThree(bool),
    BgRotation(String),
    BgImage(String),
    BgBrowse,
    BgPosition(BgPosition),
    BgAspect(bool),
    /// An image background's offset (pixels, x and y) and scale, as typed.
    BgOffset([String; 2]),
    BgScale([String; 2]),
    /// A spinner step on offset x / y (0, 1) or scale x / y (2, 3).
    BgStep(u8, i8),
    /// Offset 0, scale 1.
    BgReset,
    BgApply,
    // Image Adjust: rows 0 brightness, 1 contrast, 2 fade.
    /// A row's value from its bar.
    IaValue(u8, u8),
    /// A row's box, as typed.
    IaText(u8, String),
    /// One step down (-1) or up (+1).
    IaStep(u8, i8),
    /// Brightness 50, contrast 50, fade 0.
    IaReset,
    IaApply,
}

fn msg(m: PdfDialogMsg) -> Message {
    Message::PdfDialog(m)
}

/// Path type as the Attach dialog lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathTypeChoice(pub Pathtype);

impl PathTypeChoice {
    pub const ALL: [PathTypeChoice; 3] = [
        PathTypeChoice(Pathtype::Full),
        PathTypeChoice(Pathtype::Relative),
        PathTypeChoice(Pathtype::None),
    ];
}

impl fmt::Display for PathTypeChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self.0 {
            Pathtype::Full => t!("Full path"),
            Pathtype::Relative => t!("Relative path"),
            Pathtype::None => t!("No path"),
        };
        f.write_str(label.as_ref())
    }
}

/// Rotation of an imported page: the four right angles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RotationChoice(pub u16);

impl RotationChoice {
    pub const ALL: [RotationChoice; 4] = [
        RotationChoice(0),
        RotationChoice(90),
        RotationChoice(180),
        RotationChoice(270),
    ];
}

impl fmt::Display for RotationChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A page of the chosen file and its thumbnail.
#[derive(Clone, Debug)]
pub struct PageThumb {
    pub label: String,
    pub image: Option<image::Handle>,
}

/// Long side of a page card thumbnail, in pixels.
const THUMB_LONG_SIDE_PX: f64 = 220.0;

/// Long side of the large one-page preview, in pixels. The preview box is
/// about 300 px tall; 1600 px covers it at a UI scale up to 2x and in a wide
/// dialog, and the preview widget scales the image down to the box.
pub const PREVIEW_LONG_SIDE_PX: f64 = 1600.0;

/// The raster DPI that gives a page of `w` x `h` inches `long_side_px` pixels
/// on its long side.
pub fn long_side_dpi(long_side_px: f64, w: f64, h: f64) -> f32 {
    (long_side_px / w.max(h).max(0.1)) as f32
}

/// The sharp image of one page (0-based) for the large preview. It is not
/// kept in the shared raster memo: the dialog keeps its own copy
/// ([`SharpPreviews`]).
pub fn sharp_preview(path: &str, page: usize) -> Option<image::Handle> {
    use crate::scene::model::pdf_raster::{page_size_inches, rasterize_page_at_dpi_uncached};
    let label = (page + 1).to_string();
    let (w, h) = page_size_inches(path, &label)?;
    let dpi = long_side_dpi(PREVIEW_LONG_SIDE_PX, w, h);
    let raster = rasterize_page_at_dpi_uncached(path, &label, dpi)?;
    Some(image::Handle::from_rgba(
        raster.width,
        raster.height,
        raster.pixels.to_vec(),
    ))
}

/// The sharp preview images of one file, by page. A page is asked for once;
/// a result for another file, or for a page that is no longer the chosen
/// one, is dropped. A new file starts a new cache.
#[derive(Clone, Debug)]
pub struct SharpPreviews {
    path: String,
    /// `None`: asked for, not ready (or not drawable).
    pages: std::collections::HashMap<usize, Option<image::Handle>>,
}

impl SharpPreviews {
    pub fn new(path: &str) -> Self {
        Self {
            path: path.to_string(),
            pages: std::collections::HashMap::new(),
        }
    }

    /// Whether `page` must be rendered now: true once per page.
    pub fn want(&mut self, page: usize) -> bool {
        if self.pages.contains_key(&page) {
            return false;
        }
        self.pages.insert(page, None);
        true
    }

    /// Takes a finished render of `page` of `path` while `chosen` is the
    /// chosen page; false when it was dropped. A dropped page can be asked
    /// for again.
    pub fn accept(
        &mut self,
        path: &str,
        page: usize,
        chosen: usize,
        image: Option<image::Handle>,
    ) -> bool {
        if path != self.path || page != chosen {
            if path == self.path {
                self.pages.remove(&page);
            }
            return false;
        }
        // Not drawable: kept as asked for, so it is not tried again.
        if image.is_some() {
            self.pages.insert(page, image);
        }
        true
    }

    pub fn get(&self, page: usize) -> Option<&image::Handle> {
        self.pages.get(&page).and_then(Option::as_ref)
    }
}

/// Thumbnails of every page, about 220 px wide.
// ponytail: all pages are rasterised when the dialog opens; lazy per-row
// thumbnails if files with hundreds of pages matter.
pub fn page_thumbs(path: &str) -> Vec<PageThumb> {
    use crate::scene::model::pdf_raster::{page_count, page_size_inches, rasterize_page_at_dpi};
    let count = page_count(path).unwrap_or(0);
    (1..=count)
        .map(|n| {
            let label = n.to_string();
            let image = page_size_inches(path, &label).and_then(|(w, h)| {
                let dpi = long_side_dpi(THUMB_LONG_SIDE_PX, w, h);
                let page = rasterize_page_at_dpi(path, &label, dpi)?;
                Some(image::Handle::from_rgba(
                    page.width,
                    page.height,
                    page.pixels.to_vec(),
                ))
            });
            PageThumb { label, image }
        })
        .collect()
}

/// Thumbnails of a file's pages (PDF), sheets (DWF) or models (DGN).
pub fn item_thumbs(kind: document::entities::UnderlayType, path: &str) -> Vec<PageThumb> {
    use crate::scene::model::underlay_vector;
    if kind == document::entities::UnderlayType::Pdf {
        return page_thumbs(path);
    }
    underlay_vector::item_names(kind, path)
        .unwrap_or_default()
        .into_iter()
        .map(|label| {
            let backdrop = underlay_vector::Backdrop {
                max_channel: 0,
                light: false,
            };
            let image = underlay_vector::display_raster(kind, path, &label, &[], 220.0, backdrop)
                .map(|page| {
                    image::Handle::from_rgba(page.width, page.height, page.pixels.to_vec())
                });
            PageThumb { label, image }
        })
        .collect()
}

/// Ctrl adds or removes a page, Shift takes the range from the last click,
/// a plain click selects that page alone.
pub fn click_page(
    selected: &mut Vec<usize>,
    anchor: &mut usize,
    page: usize,
    ctrl: bool,
    shift: bool,
) {
    if shift {
        let (a, b) = if *anchor <= page {
            (*anchor, page)
        } else {
            (page, *anchor)
        };
        *selected = (a..=b).collect();
    } else if ctrl {
        match selected.iter().position(|p| *p == page) {
            Some(at) if selected.len() > 1 => {
                selected.remove(at);
            }
            Some(_) => {}
            None => {
                selected.push(page);
                selected.sort_unstable();
            }
        }
        *anchor = page;
    } else {
        *selected = vec![page];
        *anchor = page;
    }
}

// ── Shared look ────────────────────────────────────────────────────────────
//
// The PDF dialogs are built from rounded cards on a slightly raised surface,
// accent-coloured card titles, segmented choices and toggle chips, with the
// help button on the left of the footer and the named action on the right.

pub fn accent_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().primary.base.color),
    }
}

pub fn card_style(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(theme.palette().background.weak.color)),
        border: Border {
            width: 0.0,
            radius: 8.0.into(),
            color: iced::Color::TRANSPARENT,
        },
        ..Default::default()
    }
}

pub fn well_style(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(theme.palette().background.base.color)),
        border: Border {
            width: 0.0,
            radius: 6.0.into(),
            color: iced::Color::TRANSPARENT,
        },
        ..Default::default()
    }
}

/// A titled card.
pub fn card<'a>(
    title: String,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(
        column![
            text(title.to_uppercase()).size(10).style(accent_text),
            content.into()
        ]
        .spacing(8),
    )
    .padding([10, 12])
    .width(Fill)
    .style(card_style)
    .into()
}

/// Cards side by side, each as tall as the tallest: the contents lay the
/// row out and the card backgrounds fill it from below (a fill height has
/// no size inside a scrolled page).
pub(crate) fn card_row<'a>(
    cards: Vec<(Option<String>, Element<'a, Message>)>,
    spacing: f32,
) -> Element<'a, Message> {
    let backs = cards
        .iter()
        .map(|_| {
            container(Space::new())
                .width(Fill)
                .height(Fill)
                .style(card_style)
                .into()
        })
        .collect::<Vec<Element<'a, Message>>>();
    let bodies = cards
        .into_iter()
        .map(|(title, content)| {
            let mut body = column![].spacing(8);
            if let Some(title) = title {
                body = body.push(text(title.to_uppercase()).size(10).style(accent_text));
            }
            container(body.push(content))
                .padding([10, 12])
                .width(Fill)
                .into()
        })
        .collect::<Vec<Element<'a, Message>>>();
    iced::widget::Stack::new()
        .width(Fill)
        .push(row(bodies).spacing(spacing))
        .push_under(row(backs).spacing(spacing).height(Fill))
        .into()
}

/// One choice out of a few, as joined buttons.
fn segmented<'a, T: Copy + PartialEq + 'a>(
    options: Vec<(T, String)>,
    current: T,
    on: fn(T) -> PdfDialogMsg,
) -> Element<'a, Message> {
    let buttons = options.into_iter().map(|(value, label)| {
        button(text(label).size(11).width(Fill).align_x(iced::Center))
            .on_press(msg(on(value)))
            .style(button_style(value == current))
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

/// A switch shown as a chip: filled with a tick while on.
pub fn chip<'a>(label: String, on: bool, message: Message) -> Element<'a, Message> {
    chip_enabled(label, on, message, true)
}

pub fn chip_enabled<'a>(
    label: String,
    on: bool,
    message: Message,
    enabled: bool,
) -> Element<'a, Message> {
    // The tick is an SVG: the web build's font has no check-mark glyph.
    let mut content = row![].spacing(4).align_y(iced::Center);
    if on {
        content = content.push(crate::ui::icons::tinted(
            crate::ui::icons::CHECK,
            11.0,
            |theme: &Theme| theme.palette().primary.base.text,
        ));
    }
    let chip = button(content.push(text(label).size(11)))
        .style(button_style(on))
        .padding([4, 10]);
    if enabled {
        chip.on_press(message).into()
    } else {
        chip.into()
    }
}

/// A labelled field on one row; read-only while `enabled` is false. `kind`
/// is what the text reads as: the field shows when it does not.
fn field<'a>(
    kind: crate::entities::entry::EntryKind,
    label: String,
    value: &'a str,
    enabled: bool,
    label_width: f32,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let mut input = text_input("", value).size(11).padding([4, 8]).width(Fill);
    // Only a field that takes typing shows that its text does not read.
    let input: Element<'a, Message> = if enabled {
        input = input.on_input(on_input);
        crate::ui::style::panel_look::number_checked(input, value, kind, field_style)
    } else {
        input.style(field_style).into()
    };
    row![
        text(label)
            .size(11)
            .style(muted_style)
            .width(Length::Fixed(label_width)),
        input
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

/// A label and a value on one line; a long value keeps its end.
fn info_line<'a>(label: String, value: &'a str) -> Element<'a, Message> {
    const MAX: usize = 70;
    let count = value.chars().count();
    let shown = if count > MAX {
        format!(
            "…{}",
            value.chars().skip(count - (MAX - 1)).collect::<String>()
        )
    } else {
        value.to_string()
    };
    row![
        text(label)
            .size(11)
            .style(muted_style)
            .width(Length::Fixed(96.0)),
        text(shown)
            .size(11)
            .width(Fill)
            .wrapping(iced::advanced::text::Wrapping::None),
    ]
    .spacing(6)
    .into()
}

/// Help on the left, extra buttons, then Cancel and the named action.
fn footer<'a>(
    help: &'static str,
    extra: Option<Element<'a, Message>>,
    action: std::borrow::Cow<'static, str>,
    ok: PdfDialogMsg,
) -> Element<'a, Message> {
    let mut left = row![
        button(text("?").size(12))
            .on_press(msg(PdfDialogMsg::Help(help)))
            .style(button_style(false))
            .padding([5, 11])
    ]
    .spacing(6)
    .align_y(iced::Center);
    if let Some(extra) = extra {
        left = left.push(extra);
    }
    row![
        left,
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        dialog_button(action, msg(ok), true),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

/// Page thumbnails as cards; the chosen ones framed in the accent colour
/// with a ticked page number.
fn page_tiles<'a>(
    pages: &'a [PageThumb],
    selected: &[usize],
    on_click: fn(usize) -> PdfDialogMsg,
) -> Element<'a, Message> {
    let tiles = pages.iter().enumerate().map(|(index, page)| {
        let chosen = selected.contains(&index);
        let picture: Element<'a, Message> = match &page.image {
            Some(handle) => image(handle.clone()).width(Fill).height(Fill).into(),
            None => Space::new().width(Fill).height(Fill).into(),
        };
        let tick: Element<'a, Message> = if chosen {
            crate::ui::icons::themed_primary(crate::ui::icons::CHECK, 11.0)
        } else {
            Space::new().width(0.0).into()
        };
        let tile = column![
            container(picture)
                .width(Length::Fixed(132.0))
                .height(Length::Fixed(86.0))
                .padding(4)
                .style(move |theme: &Theme| container::Style {
                    background: Some(Background::Color(iced::Color::WHITE)),
                    border: Border {
                        width: if chosen { 2.5 } else { 0.0 },
                        radius: 6.0.into(),
                        color: theme.palette().primary.base.color,
                    },
                    ..Default::default()
                }),
            container(
                row![
                    tick,
                    text(page.label.clone())
                        .size(11)
                        .style(move |theme: &Theme| text::Style {
                            color: Some(if chosen {
                                theme.palette().primary.base.color
                            } else {
                                crate::ui::style::readable::muted_text(theme)
                            }),
                        })
                ]
                .spacing(4)
                .align_y(iced::Center),
            )
            .width(Length::Fixed(132.0))
            .align_x(iced::Center),
        ]
        .spacing(4);
        button(tile)
            .on_press(msg(on_click(index)))
            .padding(4)
            .style(|_: &Theme, _| button::Style::default())
            .into()
    });
    scrollable(
        iced::widget::Row::with_children(tiles.collect::<Vec<_>>())
            .spacing(6)
            .wrap()
            .vertical_spacing(6),
    )
    .height(Fill)
    .into()
}

// ── Attach PDF Underlay ────────────────────────────────────────────────────

/// Choices the Attach dialog keeps for its next opening.
#[derive(Clone)]
pub struct AttachMemory {
    pub path_type: PathTypeChoice,
    pub insert_on_screen: bool,
    pub scale_on_screen: bool,
    pub scale: String,
    pub rotation_on_screen: bool,
    pub rotation: String,
    pub details: bool,
}

impl Default for AttachMemory {
    fn default() -> Self {
        Self {
            path_type: PathTypeChoice(Pathtype::Relative),
            insert_on_screen: true,
            scale_on_screen: false,
            scale: "1.0000".into(),
            rotation_on_screen: false,
            rotation: "0".into(),
            details: false,
        }
    }
}

pub static ATTACH_MEMORY: std::sync::Mutex<Option<AttachMemory>> = std::sync::Mutex::new(None);

pub struct PdfAttachState {
    /// PDF pages, DWF sheets or DGN models.
    pub kind: document::entities::UnderlayType,
    /// DGN: sub units chosen (the scale then turns them into master units).
    pub sub_units: bool,
    /// DGN: sub units per master unit of the chosen model.
    pub sub_per_master: f64,
    /// The file read (absolute).
    pub path: String,
    pub name: String,
    /// PDF files already attached: name and read path.
    pub existing: Vec<(String, String)>,
    pub name_combo: combo_box::State<String>,
    pub pages: Vec<PageThumb>,
    pub selected: Vec<usize>,
    pub anchor: usize,
    pub path_type: PathTypeChoice,
    /// Every selected page supports GeoPDF placement in the current drawing.
    pub geopdf_available: bool,
    /// Use those transforms instead of the manual placement controls.
    pub geopdf_auto: bool,
    pub insert_on_screen: bool,
    pub insert: [String; 3],
    pub scale_on_screen: bool,
    pub scale: String,
    pub rotation_on_screen: bool,
    pub rotation: String,
    pub found_in: String,
    pub saved_path: String,
    pub page_size: String,
    /// The size text and the DGN sub units per master unit of each page,
    /// sheet or model, read with the file: a page change does not read.
    pub item_sizes: Vec<String>,
    pub item_units: Vec<f64>,
    /// The file chosen in the name list while it is read off the UI
    /// thread; a read for another file changes nothing.
    pub pending_path: Option<String>,
    pub details: bool,
}

impl PdfAttachState {
    pub fn new(existing: Vec<(String, String)>) -> Self {
        let memory = ATTACH_MEMORY
            .lock()
            .ok()
            .and_then(|m| m.clone())
            .unwrap_or_default();
        let names = existing.iter().map(|(name, _)| name.clone()).collect();
        Self {
            kind: document::entities::UnderlayType::Pdf,
            sub_units: false,
            sub_per_master: 1.0,
            path: String::new(),
            name: String::new(),
            existing,
            name_combo: combo_box::State::new(names),
            pages: Vec::new(),
            selected: vec![0],
            anchor: 0,
            path_type: memory.path_type,
            geopdf_available: false,
            geopdf_auto: false,
            insert_on_screen: memory.insert_on_screen,
            insert: ["0.0000".into(), "0.0000".into(), "0.0000".into()],
            scale_on_screen: memory.scale_on_screen,
            scale: memory.scale,
            rotation_on_screen: memory.rotation_on_screen,
            rotation: memory.rotation,
            found_in: String::new(),
            saved_path: String::new(),
            page_size: String::new(),
            item_sizes: Vec::new(),
            item_units: Vec::new(),
            pending_path: None,
            details: memory.details,
        }
    }

    pub fn remember(&self) {
        if let Ok(mut m) = ATTACH_MEMORY.lock() {
            *m = Some(AttachMemory {
                path_type: self.path_type,
                insert_on_screen: self.insert_on_screen,
                scale_on_screen: self.scale_on_screen,
                scale: self.scale.clone(),
                rotation_on_screen: self.rotation_on_screen,
                rotation: self.rotation.clone(),
                details: self.details,
            });
        }
    }

    pub fn page_labels(&self) -> Vec<String> {
        self.selected
            .iter()
            .filter_map(|i| self.pages.get(*i).map(|p| p.label.clone()))
            .collect()
    }
}

pub fn view_attach<'a>(
    state: &'a PdfAttachState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    // File: the attached PDFs to pick from, Browse, and the page count.
    let name_combo = combo_box(
        &state.name_combo,
        "",
        (!state.name.is_empty()).then_some(&state.name),
        |chosen: String| msg(PdfDialogMsg::AttachName(chosen)),
    )
    .size(12)
    .padding([5, 8])
    .width(Fill);
    use document::entities::UnderlayType;
    let count_text = match state.kind {
        UnderlayType::Pdf => crate::tf!("{count} pages", count = state.pages.len()),
        UnderlayType::Dwf => crate::tf!("{count} sheets", count = state.pages.len()),
        UnderlayType::Dgn => crate::tf!("{count} models", count = state.pages.len()),
    };
    let count = container(text(count_text).size(11).style(accent_text))
        .padding([4, 10])
        .style(well_style);
    let file = row![
        name_combo,
        count,
        button(text(t!("Browse...")).size(11))
            .on_press(msg(PdfDialogMsg::AttachBrowse))
            .style(button_style(false))
            .padding([5, 12]),
    ]
    .spacing(8)
    .align_y(iced::Center);

    // Pages: the thumbnails, then which ones are chosen.
    let chosen = state.page_labels().join(", ");
    let (items_title, chosen_text, size_label) = match state.kind {
        UnderlayType::Pdf => (
            t!("Pages"),
            crate::tf!("Selected pages: {pages}", pages = chosen),
            t!("Page size:"),
        ),
        UnderlayType::Dwf => (
            t!("Sheets"),
            crate::tf!("Selected sheet: {sheet}", sheet = chosen),
            t!("Sheet size:"),
        ),
        UnderlayType::Dgn => (
            t!("Models"),
            crate::tf!("Selected model: {model}", model = chosen),
            t!("Model size:"),
        ),
    };
    let pages = card(
        items_title.into_owned(),
        column![
            container(page_tiles(
                &state.pages,
                &state.selected,
                PdfDialogMsg::AttachPage
            ))
            .padding(6)
            .height(Length::Fixed(226.0))
            .width(Fill)
            .style(well_style),
            text(chosen_text).size(11).style(muted_style),
        ]
        .spacing(6),
    );

    // Placement: GeoPDF can provide the complete transform. Otherwise the
    // insertion point, scale and rotation each have an "On screen" chip.
    let placement = pdf_attach_placement(state);

    let path = card(
        t!("Path type").into_owned(),
        segmented(
            PathTypeChoice::ALL
                .iter()
                .map(|c| (*c, c.to_string()))
                .collect(),
            state.path_type,
            PdfDialogMsg::AttachPathType,
        ),
    );

    let details = card(
        t!("File details").into_owned(),
        column![
            info_line(t!("Found in:").into_owned(), &state.found_in),
            info_line(t!("Saved path:").into_owned(), &state.saved_path),
            info_line(size_label.into_owned(), &state.page_size),
        ]
        .spacing(4),
    );

    let mut right = column![placement, path]
        .spacing(8)
        .width(Length::FillPortion(2));
    // A DGN model is attached in its master or its sub units.
    if state.kind == UnderlayType::Dgn {
        right = right.push(card(
            t!("Conversion units").into_owned(),
            column![
                segmented(
                    vec![
                        (false, t!("Master units").into_owned()),
                        (true, t!("Sub units").into_owned())
                    ],
                    state.sub_units,
                    PdfDialogMsg::AttachSubUnits,
                ),
                text(crate::tf!(
                    "Sub units make the default scale {scale}",
                    scale = 1.0 / state.sub_per_master.max(1e-12)
                ))
                .size(11)
                .style(muted_style),
            ]
            .spacing(6),
        ));
    }
    let body = row![
        column![pages, details]
            .spacing(8)
            .width(Length::FillPortion(3)),
        right,
    ]
    .spacing(10);

    column![
        file,
        body,
        footer("attach", None, t!("Attach"), PdfDialogMsg::AttachOk)
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

/// Insertion point, scale and rotation, or the place a GeoPDF states itself.
fn pdf_attach_placement(state: &PdfAttachState) -> Element<'_, Message> {
    let geopdf_auto = state.geopdf_available && state.geopdf_auto;
    let mut automatic = checkbox(geopdf_auto)
        .label(crate::tr!("insert", "pdfui-place-automatically-geopdf"))
        .size(14)
        .text_size(11);
    if state.geopdf_available {
        automatic = automatic.on_toggle(|on| msg(PdfDialogMsg::AttachGeoPdfAuto(on)));
    }
    let on_screen = t!("On screen").into_owned();
    let manual_enabled = !geopdf_auto;
    let insert_enabled = manual_enabled && !state.insert_on_screen;
    let xyz = row![
        field(
            crate::entities::entry::LENGTH,
            "X".into(),
            &state.insert[0],
            insert_enabled,
            12.0,
            |v| msg(PdfDialogMsg::AttachInsert(0, v))
        ),
        field(
            crate::entities::entry::LENGTH,
            "Y".into(),
            &state.insert[1],
            insert_enabled,
            12.0,
            |v| msg(PdfDialogMsg::AttachInsert(1, v))
        ),
        field(
            crate::entities::entry::LENGTH,
            "Z".into(),
            &state.insert[2],
            insert_enabled,
            12.0,
            |v| msg(PdfDialogMsg::AttachInsert(2, v))
        ),
    ]
    .spacing(8);
    let heading =
        |label: std::borrow::Cow<'static, str>, on: bool, message: Message, enabled: bool| {
            let label = text(label).size(11).width(Fill);
            row![
                if enabled {
                    label
                } else {
                    label.style(muted_style)
                },
                chip_enabled(on_screen.clone(), on, message, enabled)
            ]
            .align_y(iced::Center)
        };
    card(
        t!("Placement").into_owned(),
        column![
            automatic,
            heading(
                t!("Insertion point"),
                state.insert_on_screen,
                msg(PdfDialogMsg::AttachInsertOnScreen(!state.insert_on_screen)),
                manual_enabled
            ),
            xyz,
            heading(
                t!("Scale"),
                state.scale_on_screen,
                msg(PdfDialogMsg::AttachScaleOnScreen(!state.scale_on_screen)),
                manual_enabled
            ),
            field(
                crate::entities::entry::EntryKind::Scalar,
                String::new(),
                &state.scale,
                manual_enabled && !state.scale_on_screen,
                0.0,
                |v| msg(PdfDialogMsg::AttachScale(v))
            ),
            heading(
                t!("Rotation"),
                state.rotation_on_screen,
                msg(PdfDialogMsg::AttachRotationOnScreen(
                    !state.rotation_on_screen
                )),
                manual_enabled
            ),
            field(
                crate::entities::entry::EntryKind::Angle,
                String::new(),
                &state.rotation,
                manual_enabled && !state.rotation_on_screen,
                0.0,
                |v| msg(PdfDialogMsg::AttachRotation(v))
            ),
        ]
        .spacing(6),
    )
}

// ── Attach Point Cloud ─────────────────────────────────────────────────────

/// The Attach Point Cloud dialog: the scan or project chosen, what it
/// holds, and how it is placed.
pub struct PointCloudAttachState {
    /// The file read (absolute).
    pub path: String,
    pub name: String,
    pub preview: Option<image::Handle>,
    /// "1 scan · 365281 points".
    pub summary: String,
    /// Which data the scans carry (colour, intensity, normals; then
    /// classification and segmentation).
    pub data: String,
    pub data_more: String,
    /// Width × length × height.
    pub size: String,
    pub unit: String,
    pub found_in: String,
    pub saved_path: String,
    pub path_type: PathTypeChoice,
    pub insert_on_screen: bool,
    pub insert: [String; 3],
    pub scale_on_screen: bool,
    pub scale: String,
    pub rotation_on_screen: bool,
    pub rotation: String,
    pub lock: bool,
    pub zoom: bool,
    /// The box around the points, in the file's coordinates.
    pub bounds: Option<[[f64; 3]; 2]>,
    /// The read that the window shows, for the attach.
    pub read: crate::scene::model::point_cloud::PendingRead,
    pub georeferenced: bool,
    pub scaled: bool,
    /// The combined factor, worked out from the position until it is typed.
    pub factor: String,
    pub factor_typed: bool,
    /// What the factor was worked out with, or why there is none.
    pub factor_note: String,
    /// The point that stays in place, the middle of the cloud until typed.
    pub fixed: [String; 2],
    pub fixed_typed: bool,
    /// What to look at before attaching.
    pub warning: String,
}

/// A switch that cannot be used here: dimmed, not pressable.
fn off_chip<'a>(label: String) -> Element<'a, Message> {
    container(text(label).size(11).style(muted_style))
        .padding([4, 10])
        .into()
}

/// The two questions, and the combined factor when they ask for one.
fn georeferencing<'a>(state: &'a PointCloudAttachState) -> Element<'a, Message> {
    let tick = |label: String, on: bool, message: fn(bool) -> PdfDialogMsg| {
        checkbox(on).label(label).size(14).text_size(11).on_toggle(move |on| msg(message(on)))
    };
    let note = |said: String| text(said).size(10).style(muted_style);
    let mut content = column![
        tick(t!("Georeferenced").into_owned(), state.georeferenced, PdfDialogMsg::CloudGeoreferenced),
        tick(t!("Scaled to grid").into_owned(), state.scaled, PdfDialogMsg::CloudScaled),
    ]
    .spacing(6);
    if state.georeferenced && !state.scaled {
        content = content
            .push(text(t!("Scale factor: combined (grid and height)")).size(11))
            .push(field(
                crate::entities::entry::EntryKind::Scalar,
                String::new(),
                &state.factor,
                true,
                0.0,
                |v| msg(PdfDialogMsg::CloudFactor(v)),
            ))
            .push(note(state.factor_note.clone()))
            .push(text(t!("Stays in place (type the scanner's point if known)")).size(11))
            .push(
                row![
                    field(crate::entities::entry::LENGTH, "E".into(), &state.fixed[0], true, 12.0, |v| {
                        msg(PdfDialogMsg::CloudFixed(0, v))
                    }),
                    field(crate::entities::entry::LENGTH, "N".into(), &state.fixed[1], true, 12.0, |v| {
                        msg(PdfDialogMsg::CloudFixed(1, v))
                    }),
                ]
                .spacing(8),
            );
    }
    if !state.warning.is_empty() {
        content = content.push(text(state.warning.as_str()).size(11).style(|theme: &Theme| text::Style {
            color: Some(crate::ui::style::chrome::warning(theme)),
        }));
    }
    card(t!("Georeferencing").into_owned(), content)
}

pub fn view_point_cloud_attach<'a>(
    state: &'a PointCloudAttachState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let file = row![
        text_input("", &state.name)
            .size(12)
            .padding([5, 8])
            .width(Fill)
            .style(field_style),
        container(text(state.summary.clone()).size(11).style(accent_text))
            .padding([4, 10])
            .style(well_style),
        button(text(t!("Browse...")).size(11))
            .on_press(msg(PdfDialogMsg::CloudBrowse))
            .style(button_style(false))
            .padding([5, 12]),
    ]
    .spacing(8)
    .align_y(iced::Center);

    let picture: Element<'a, Message> = match &state.preview {
        Some(handle) => image(handle.clone()).width(Fill).height(Fill).into(),
        None => Space::new().width(Fill).height(Fill).into(),
    };
    let preview = card(
        t!("Preview").into_owned(),
        container(picture)
            .padding(6)
            .height(Length::Fixed(160.0))
            .width(Fill)
            .style(well_style),
    );

    let details = card(
        t!("File details").into_owned(),
        column![
            info_line(t!("Found in:").into_owned(), &state.found_in),
            info_line(t!("Saved path:").into_owned(), &state.saved_path),
            info_line(t!("Data:").into_owned(), &state.data),
            info_line(String::new(), &state.data_more),
            info_line(t!("Size:").into_owned(), &state.size),
            info_line(t!("Unit:").into_owned(), &state.unit),
        ]
        .spacing(4),
    );

    let placement = cloud_placement_card(state);
    let path = card(
        t!("Path type").into_owned(),
        segmented(
            PathTypeChoice::ALL
                .iter()
                .map(|c| (*c, c.to_string()))
                .collect(),
            state.path_type,
            PdfDialogMsg::CloudPathType,
        ),
    );
    let options = card(
        t!("Options").into_owned(),
        column![
            off_chip(t!("Use geographic location").into_owned()),
            chip(
                t!("Lock point cloud").into_owned(),
                state.lock,
                msg(PdfDialogMsg::CloudLock(!state.lock))
            ),
            chip(
                t!("Zoom to point cloud").into_owned(),
                state.zoom,
                msg(PdfDialogMsg::CloudZoom(!state.zoom))
            ),
        ]
        .spacing(6),
    );

    let body = row![
        column![preview, georeferencing(state), details]
            .spacing(8)
            .width(Length::FillPortion(3)),
        column![placement, path, options]
            .spacing(8)
            .width(Length::FillPortion(2)),
    ]
    .spacing(10);
    column![
        file,
        body,
        footer("pointcloud", None, t!("Attach"), PdfDialogMsg::CloudOk)
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

/// Insertion point, scale and rotation, each typed or picked on screen.
fn cloud_placement_card(state: &PointCloudAttachState) -> Element<'_, Message> {
    let on_screen = t!("On screen").into_owned();
    let heading = |label: std::borrow::Cow<'static, str>, on: bool, message: Message| {
        row![
            text(label).size(11).width(Fill),
            chip(on_screen.clone(), on, message)
        ]
        .align_y(iced::Center)
    };
    let insert_enabled = !state.insert_on_screen;
    let xyz = row![
        field(
            crate::entities::entry::LENGTH,
            "X".into(),
            &state.insert[0],
            insert_enabled,
            12.0,
            |v| msg(PdfDialogMsg::CloudInsert(0, v))
        ),
        field(
            crate::entities::entry::LENGTH,
            "Y".into(),
            &state.insert[1],
            insert_enabled,
            12.0,
            |v| msg(PdfDialogMsg::CloudInsert(1, v))
        ),
        field(
            crate::entities::entry::LENGTH,
            "Z".into(),
            &state.insert[2],
            insert_enabled,
            12.0,
            |v| msg(PdfDialogMsg::CloudInsert(2, v))
        ),
    ]
    .spacing(8);
    card(
        t!("Placement").into_owned(),
        column![
            heading(
                t!("Insertion point"),
                state.insert_on_screen,
                msg(PdfDialogMsg::CloudInsertOnScreen(!state.insert_on_screen))
            ),
            xyz,
            heading(
                t!("Scale"),
                state.scale_on_screen,
                msg(PdfDialogMsg::CloudScaleOnScreen(!state.scale_on_screen))
            ),
            field(
                crate::entities::entry::EntryKind::Scalar,
                String::new(),
                &state.scale,
                !state.scale_on_screen,
                0.0,
                |v| msg(PdfDialogMsg::CloudScale(v))
            ),
            heading(
                t!("Rotation"),
                state.rotation_on_screen,
                msg(PdfDialogMsg::CloudRotationOnScreen(
                    !state.rotation_on_screen
                ))
            ),
            field(
                crate::entities::entry::EntryKind::Angle,
                String::new(),
                &state.rotation,
                !state.rotation_on_screen,
                0.0,
                |v| msg(PdfDialogMsg::CloudRotation(v))
            ),
        ]
        .spacing(6),
    )
}

// ── Underlay Layers ────────────────────────────────────────────────────────

/// One PDF underlay the dialog can show: its name, its file's layers, and
/// which of them it turns off.
#[derive(Clone)]
pub struct LayerTarget {
    pub name: String,
    pub handle: document::Handle,
    pub layers: Vec<String>,
    pub hidden: Vec<String>,
}

pub struct UnderlayLayersState {
    pub targets: Vec<LayerTarget>,
    pub current: usize,
    pub search: String,
}

pub fn view_layers<'a>(
    state: &'a UnderlayLayersState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let names: Vec<String> = state.targets.iter().map(|t| t.name.clone()).collect();
    let target = state.targets.get(state.current);
    let has_underlays = !names.is_empty();
    let underlay = pick_list(target.map(|t| t.name.clone()), names, |n: &String| {
        n.clone()
    });
    // No underlays: the list stays empty and disabled.
    let underlay = if has_underlays {
        underlay.on_select(|n| msg(PdfDialogMsg::LayersUnderlay(n)))
    } else {
        underlay
    }
    .text_size(12)
    .padding([5, 8])
    .width(Fill);
    let search = text_input(t!("Search for layer").as_ref(), &state.search)
        .on_input(|s| msg(PdfDialogMsg::LayersSearch(s)))
        .size(11)
        .padding([5, 8])
        .width(Fill)
        .style(field_style);

    let (total, hidden) = target.map_or((0, 0), |t| (t.layers.len(), t.hidden.len()));
    let summary = text(crate::tf!(
        "{count} layers, {hidden} hidden",
        count = total,
        hidden = hidden
    ))
    .size(11)
    .style(muted_style);

    // Each layer: its name and an On / Off switch.
    let body: Element<'a, Message> = match target {
        Some(t) if !t.layers.is_empty() => {
            let needle = state.search.to_lowercase();
            let rows = t
                .layers
                .iter()
                .filter(|name| needle.is_empty() || name.to_lowercase().contains(&needle))
                .map(|name| {
                    let on = !t.hidden.contains(name);
                    let switch = button(
                        text(if on { t!("On") } else { t!("Off") })
                            .size(11)
                            .width(Fill)
                            .align_x(iced::Center),
                    )
                    .on_press(msg(PdfDialogMsg::LayersToggle(name.clone())))
                    .style(button_style(on))
                    .padding([3, 6])
                    .width(Length::Fixed(64.0));
                    container(
                        row![text(name.clone()).size(12).width(Fill), switch].align_y(iced::Center),
                    )
                    .padding([5, 10])
                    .style(well_style)
                    .into()
                });
            scrollable(iced::widget::Column::with_children(rows.collect::<Vec<_>>()).spacing(4))
                .height(Fill)
                .into()
        }
        _ => container(
            text(t!("This file does not contain any layers"))
                .size(11)
                .style(muted_style),
        )
        .width(Fill)
        .height(Fill)
        .align_x(iced::Center)
        .align_y(iced::Center)
        .into(),
    };

    column![
        card(t!("Underlay").into_owned(), underlay),
        card(
            t!("Layers").into_owned(),
            column![
                search,
                summary,
                container(body).height(Length::Fixed(250.0))
            ]
            .spacing(6)
        ),
        footer("layers", None, t!("Apply"), PdfDialogMsg::LayersOk),
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

// ── PDF Import Settings ────────────────────────────────────────────────────

/// Content as chips, layers as a segmented choice, options as chips.
fn settings_cards<'a>(
    s: &'a PdfImportSettings,
) -> (
    Element<'a, Message>,
    Element<'a, Message>,
    Element<'a, Message>,
) {
    let fills = if s.vector {
        chip(
            t!("Solid fills").into_owned(),
            s.fills,
            msg(PdfDialogMsg::Fills(!s.fills)),
        )
    } else {
        chip(t!("Solid fills").into_owned(), s.fills, Message::Noop)
    };
    let content = card(
        t!("PDF data to import").into_owned(),
        row![
            chip(
                t!("Vector geometry").into_owned(),
                s.vector,
                msg(PdfDialogMsg::Vector(!s.vector))
            ),
            fills,
            chip(
                t!("TrueType text").into_owned(),
                s.text,
                msg(PdfDialogMsg::Text(!s.text))
            ),
            chip(
                t!("Raster images").into_owned(),
                s.raster,
                msg(PdfDialogMsg::Raster(!s.raster))
            ),
        ]
        .extend(s.raster.then(|| {
            chip(
                t!("Embed images in DWG").into_owned(),
                s.embed_images,
                msg(PdfDialogMsg::EmbedImages(!s.embed_images)),
            )
        }))
        .spacing(6)
        .wrap()
        .vertical_spacing(6),
    );
    let layers = card(
        t!("Layers").into_owned(),
        segmented(
            vec![
                (ImportLayers::Pdf, t!("Use PDF layers").into_owned()),
                (
                    ImportLayers::Object,
                    t!("Create object layers").into_owned(),
                ),
                (ImportLayers::Current, t!("Current layer").into_owned()),
            ],
            s.layers,
            PdfDialogMsg::Layers,
        ),
    );
    let options = card(
        t!("Import options").into_owned(),
        row![
            chip(
                t!("Import as block").into_owned(),
                s.as_block,
                msg(PdfDialogMsg::AsBlock(!s.as_block))
            ),
            chip(
                t!("Join line and arc segments").into_owned(),
                s.join,
                msg(PdfDialogMsg::Join(!s.join))
            ),
            chip(
                t!("Convert solid fills to hatches").into_owned(),
                s.hatches,
                msg(PdfDialogMsg::Hatches(!s.hatches))
            ),
            chip(
                t!("Apply lineweight properties").into_owned(),
                s.lineweights,
                msg(PdfDialogMsg::Lineweights(!s.lineweights))
            ),
            chip(
                t!("Infer linetypes from collinear dashes").into_owned(),
                s.linetypes,
                msg(PdfDialogMsg::Linetypes(!s.linetypes))
            ),
        ]
        .spacing(6)
        .wrap()
        .vertical_spacing(6),
    );
    (content, layers, options)
}

pub fn view_import_settings<'a>(
    settings: &'a PdfImportSettings,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let (content, layers, options) = settings_cards(settings);
    let more = button(text(t!("Options...")).size(11))
        .on_press(msg(PdfDialogMsg::Options))
        .style(button_style(false))
        .padding([5, 12]);
    column![
        content,
        layers,
        options,
        footer(
            "settings",
            Some(more.into()),
            t!("Save"),
            PdfDialogMsg::SettingsOk
        ),
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

// ── Text to MText Settings (TXT2MTXT) ──────────────────────────────────────

/// A labelled switch; inactive (dimmed) while `on` is None.
fn t2m_switch<'a>(
    label: String,
    hint: String,
    value: bool,
    on: Option<fn(bool) -> PdfDialogMsg>,
) -> Element<'a, Message> {
    let enabled = on.is_some();
    let mut switch = iced::widget::toggler(value).size(18.0);
    if let Some(on) = on {
        switch = switch.on_toggle(move |v| msg(on(v)));
    }
    let dim = move |theme: &Theme| text::Style {
        color: Some(theme.palette().background.strong.color),
    };
    let name = text(label).size(12);
    let name = if enabled { name } else { name.style(dim) };
    row![
        switch,
        name,
        text(hint)
            .size(11)
            .style(if enabled { muted_style } else { dim }),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

/// Top-down or selection order, as joined buttons; inactive without `enabled`.
fn t2m_order<'a>(select_order: bool, enabled: bool) -> Element<'a, Message> {
    let choice = |value: bool, label: String| -> Element<'a, Message> {
        let chosen = enabled && value == select_order;
        button(text(label).size(11).width(Fill).align_x(iced::Center))
            .on_press_maybe(enabled.then(|| msg(PdfDialogMsg::T2mSelectOrder(value))))
            .style(move |theme: &Theme, status| {
                let mut style = button_style(chosen)(theme, status);
                if !enabled {
                    style.text_color = theme.palette().background.strong.color;
                }
                style
            })
            .padding([5, 6])
            .width(Fill)
            .into()
    };
    container(
        row![
            choice(false, crate::tr!("txt2mtxt", "top-down")),
            choice(true, crate::tr!("txt2mtxt", "selection-order"))
        ]
        .spacing(2),
    )
    .padding(2)
    .width(Length::Fixed(300.0))
    .style(well_style)
    .into()
}

/// A text sample in a well, one line per entry.
fn t2m_sample<'a>(lines: Vec<String>, framed: bool, width: f32) -> Element<'a, Message> {
    let body = iced::widget::Column::with_children(
        lines
            .into_iter()
            .map(|l| text(l).size(12).font(iced::Font::MONOSPACE).into())
            .collect::<Vec<_>>(),
    )
    .spacing(6);
    let inner = container(body).padding([6, 8]).width(Fill);
    let inner: Element<'a, Message> = if framed {
        inner
            .style(|theme: &Theme| container::Style {
                border: Border {
                    width: 1.0,
                    radius: 2.0.into(),
                    color: theme.palette().primary.base.color,
                },
                ..Default::default()
            })
            .into()
    } else {
        inner.into()
    };
    container(inner)
        .padding(6)
        .width(Length::Fixed(width))
        .height(Length::Fixed(86.0))
        .style(well_style)
        .into()
}

pub fn view_txt2mtxt_settings<'a>(
    s: &'a crate::modules::annotate::txt2mtxt::Txt2MtxtSettings,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let result = card(
        crate::tr!("txt2mtxt", "result"),
        column![
            t2m_switch(
                crate::tr!("txt2mtxt", "combine"),
                String::new(),
                s.combine,
                Some(PdfDialogMsg::T2mCombine),
            ),
            column![
                text(crate::tr!("txt2mtxt", "order"))
                    .size(11)
                    .style(muted_style),
                t2m_order(s.select_order, s.combine),
            ]
            .spacing(6)
            .padding(iced::Padding::ZERO.left(44)),
            text(crate::tr!("txt2mtxt", "combine-note"))
                .size(11)
                .style(muted_style),
        ]
        .spacing(8),
    );
    let lines = card(
        crate::tr!("txt2mtxt", "lines"),
        column![
            t2m_switch(
                crate::tr!("txt2mtxt", "wrap"),
                crate::tr!("txt2mtxt", "wrap-hint"),
                s.word_wrap,
                s.combine
                    .then_some(PdfDialogMsg::T2mWrap as fn(bool) -> PdfDialogMsg),
            ),
            t2m_switch(
                crate::tr!("txt2mtxt", "uniform"),
                crate::tr!("txt2mtxt", "uniform-hint"),
                s.uniform_spacing || s.word_wrap,
                (s.combine && !s.word_wrap)
                    .then_some(PdfDialogMsg::T2mUniform as fn(bool) -> PdfDialogMsg),
            ),
        ]
        .spacing(10),
    );
    let sample: Vec<String> = ["First line", "Second line", "Third line"]
        .into_iter()
        .map(String::from)
        .collect();
    let (count, out) = if !s.combine {
        (3, sample.clone())
    } else if s.word_wrap {
        (
            1,
            vec!["First line Second line Third".into(), "line".into()],
        )
    } else {
        (1, sample.clone())
    };
    let preview = container(
        row![
            column![
                text(crate::tr!("txt2mtxt", "selected"))
                    .size(11)
                    .style(muted_style),
                t2m_sample(sample, false, 190.0)
            ]
            .spacing(4),
            text("→").size(20).style(accent_text),
            column![
                text(crate::tr!("txt2mtxt", "result-count", count = count))
                    .size(11)
                    .style(muted_style),
                t2m_sample(out, true, 262.0)
            ]
            .spacing(4),
        ]
        .spacing(14)
        .align_y(iced::Center),
    )
    .padding([10, 12])
    .width(Fill)
    .style(card_style);
    column![
        result,
        lines,
        preview,
        footer(
            "txt2mtxt",
            None,
            crate::tr!("txt2mtxt", "apply").into(),
            PdfDialogMsg::T2mOk,
        ),
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

// ── Property Settings (MATCHPROP) ──────────────────────────────────────────

/// MATCHPROP's Property Settings window: the MATCHMODE being edited and the
/// source object's basic values, in the order colour, layer, linetype,
/// linetype scale, lineweight, transparency, thickness, plot style.
#[derive(Debug, Clone)]
pub struct MatchPropDialog {
    pub mode: u32,
    pub values: [String; 8],
    /// The source colour as drawn (a by-layer colour through its layer).
    pub swatch: Option<[u8; 3]>,
    /// False under colour-dependent plot styles: the row is shown off.
    pub plot_style: bool,
}

impl MatchPropDialog {
    /// The bits a switch in the window stands for.
    pub fn switchable(&self) -> u32 {
        use crate::entities::match_props::MatchOpts as M;
        M::NAMES
            .iter()
            .map(|(bit, _)| *bit)
            .filter(|bit| self.plot_style || *bit != M::PLOTSTYLE)
            .fold(0, |all, bit| all | bit)
    }
}

pub fn view_matchprop_settings<'a>(
    s: &'a MatchPropDialog,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    use crate::entities::match_props::MatchOpts as M;
    let dim = |theme: &Theme| text::Style {
        color: Some(theme.palette().background.strong.color),
    };
    let basic = [
        (M::COLOR, crate::tr!("matchprop-settings", "color")),
        (M::LAYER, crate::tr!("matchprop-settings", "layer")),
        (M::LTYPE, crate::tr!("matchprop-settings", "linetype")),
        (M::LTSCALE, crate::tr!("matchprop-settings", "ltscale")),
        (
            M::LINEWEIGHT,
            crate::tr!("matchprop-settings", "lineweight"),
        ),
        (
            M::TRANSPARENCY,
            crate::tr!("matchprop-settings", "transparency"),
        ),
        (M::THICKNESS, crate::tr!("matchprop-settings", "thickness")),
        (M::PLOTSTYLE, crate::tr!("matchprop-settings", "plotstyle")),
    ];
    let rows = basic
        .into_iter()
        .zip(s.values.iter())
        .map(|((bit, label), value)| {
            let enabled = bit != M::PLOTSTYLE || s.plot_style;
            let on = enabled && s.mode & bit != 0;
            let mut switch = iced::widget::toggler(on).size(18.0);
            if enabled {
                switch = switch.on_toggle(move |_| msg(PdfDialogMsg::MpToggle(bit)));
            }
            let name = text(label).size(12).width(Length::Fixed(140.0));
            let name = if enabled { name } else { name.style(dim) };
            let mut shown = row![].spacing(6).align_y(iced::Center);
            if let (M::COLOR, Some([r, g, b])) = (bit, s.swatch) {
                shown = shown.push(crate::ui::color_select::swatch(iced::Color::from_rgb8(
                    r, g, b,
                )));
            }
            shown = shown.push(text(value.as_str()).size(11).style(if enabled {
                muted_style
            } else {
                dim
            }));
            if !enabled {
                shown = shown.push(
                    text(crate::tr!("matchprop-settings", "plotstyle-off"))
                        .size(10)
                        .style(dim),
                );
            }
            container(row![switch, name, shown].spacing(10).align_y(iced::Center))
                .padding([3, 8])
                .width(Fill)
                .style(move |theme: &Theme| {
                    if on {
                        well_style(theme)
                    } else {
                        container::Style::default()
                    }
                })
                .into()
        })
        .collect::<Vec<Element<'a, Message>>>();
    let basic = card(
        crate::tr!("matchprop-settings", "basic"),
        column![
            row![
                Space::new().width(Length::Fixed(44.0)),
                text(crate::tr!("matchprop-settings", "property"))
                    .size(10)
                    .style(muted_style)
                    .width(Length::Fixed(146.0)),
                text(crate::tr!("matchprop-settings", "source"))
                    .size(10)
                    .style(muted_style),
            ],
            iced::widget::Column::with_children(rows).spacing(2),
        ]
        .spacing(4),
    );

    let special = [
        (M::DIM, crate::tr!("matchprop-settings", "dimension")),
        (M::TEXT, crate::tr!("matchprop-settings", "text")),
        (M::HATCH, crate::tr!("matchprop-settings", "hatch")),
        (M::POLYLINE, crate::tr!("matchprop-settings", "polyline")),
        (M::VIEWPORT, crate::tr!("matchprop-settings", "viewport")),
        (M::TABLE, crate::tr!("matchprop-settings", "table")),
        (M::MATERIAL, crate::tr!("matchprop-settings", "material")),
        (M::MLEADER, crate::tr!("matchprop-settings", "multileader")),
        (M::CENTER, crate::tr!("matchprop-settings", "center")),
    ];
    let mut grid = column![].spacing(6);
    let mut chips = special.into_iter().peekable();
    while chips.peek().is_some() {
        let line = chips.by_ref().take(3).map(|(bit, label)| {
            container(chip(
                label,
                s.mode & bit != 0,
                msg(PdfDialogMsg::MpToggle(bit)),
            ))
            .width(Fill)
            .into()
        });
        grid = grid.push(iced::widget::Row::with_children(line.collect::<Vec<_>>()).spacing(6));
    }
    let special = card(crate::tr!("matchprop-settings", "special"), grid);

    let on = s.mode & s.switchable();
    let quick = row![
        button(text(crate::tr!("matchprop-settings", "all")).size(11))
            .on_press(msg(PdfDialogMsg::MpAll))
            .style(button_style(on == s.switchable()))
            .padding([5, 10]),
        button(text(crate::tr!("matchprop-settings", "none")).size(11))
            .on_press(msg(PdfDialogMsg::MpNone))
            .style(button_style(on == 0))
            .padding([5, 10]),
        text(crate::tr!(
            "matchprop-settings",
            "count",
            on = on.count_ones(),
            total = s.switchable().count_ones()
        ))
        .size(11)
        .style(muted_style),
    ]
    .spacing(4)
    .align_y(iced::Center);
    column![
        basic,
        special,
        footer(
            "matchprop",
            Some(quick.into()),
            crate::tr!("matchprop-settings", "apply").into(),
            PdfDialogMsg::MpOk,
        ),
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

// ── Import PDF (File) ──────────────────────────────────────────────────────

pub struct PdfImportFileState {
    pub path: String,
    pub pages: Vec<PageThumb>,
    /// "200 × 100 mm" for each page, read with the pages.
    pub page_sizes: Vec<String>,
    pub selected: usize,
    /// Sharp images for the large preview, rendered one page at a time.
    pub sharp: SharpPreviews,
    pub page_text: String,
    pub insert_on_screen: bool,
    pub scale: String,
    pub rotation: RotationChoice,
    pub page_size: String,
    pub settings: PdfImportSettings,
}

/// The image the large preview shows for the chosen page: the sharp one once
/// it is rendered, otherwise none (the window shows a placeholder; the card
/// thumbnail is too small to be shown enlarged).
pub fn preview_image(state: &PdfImportFileState) -> Option<image::Handle> {
    state.sharp.get(state.selected).cloned()
}

/// What the Import PDF window's read of a file found.
#[derive(Debug)]
pub enum PdfImportFileRead {
    /// The file needs a password first.
    Locked {
        stage: crate::scene::model::pdf_password::Stage,
        remembered: bool,
    },
    /// The pages with their sizes; `remembered` when a password supplied
    /// earlier opened the file.
    Pages {
        pages: Vec<PageThumb>,
        page_sizes: Vec<String>,
        remembered: bool,
    },
}

/// The pages of a PDFATTACH with the GeoPDF placement that the read found
/// for each (`None`: the page keeps the placement of the command).
#[derive(Debug, Clone)]
pub struct PlacedPdfPages {
    pub label: String,
    pub kind: document::entities::UnderlayType,
    pub path: String,
    pub pages: Vec<(String, document::EntityType)>,
    pub placements: Vec<Option<crate::io::geopdf::GeoPlacement>>,
}

/// What the read of a PDF, DWF or DGN file for the Attach window found.
#[derive(Debug)]
pub enum UnderlayAttachRead {
    /// The file cannot be read: the error.
    Failed(String),
    /// A DWF or DGN file that has no sheet or model.
    NoItems,
    /// The PDF file needs a password first.
    Locked {
        stage: crate::scene::model::pdf_password::Stage,
        remembered: bool,
    },
    /// The pages (PDF), sheets (DWF) or models (DGN), with the size text
    /// and the sub units per master unit of each; `remembered` when a
    /// password supplied earlier opened the file.
    Items {
        pages: Vec<PageThumb>,
        sizes: Vec<String>,
        units: Vec<f64>,
        remembered: bool,
    },
}

pub fn view_import_file<'a>(
    state: &'a PdfImportFileState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let file_name = std::path::Path::new(&state.path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let file = row![
        container(text(file_name).size(12))
            .padding([6, 10])
            .width(Fill)
            .style(well_style),
        button(text(t!("Browse...")).size(11))
            .on_press(msg(PdfDialogMsg::ImportBrowse))
            .style(button_style(false))
            .padding([5, 12]),
    ]
    .spacing(8)
    .align_y(iced::Center);

    // One page at a time: a large preview with previous / next.
    let count = state.pages.len();
    // The sharp image once it is ready. The small thumbnail is never shown
    // enlarged: until the sharp image arrives the box keeps its size and
    // shows a placeholder.
    let preview: Element<'a, Message> = match preview_image(state) {
        Some(handle) => image(handle).width(Fill).height(Fill).into(),
        None => container(
            text(t!("Rendering preview..."))
                .size(12)
                .color(iced::Color::from_rgb8(0x77, 0x77, 0x77)),
        )
        .center_x(Fill)
        .center_y(Fill)
        .into(),
    };
    let step = |icon: Element<'a, Message>, to: Option<usize>| {
        button(icon)
            .on_press_maybe(to.map(|p| msg(PdfDialogMsg::ImportPage(p))))
            .style(button_style(false))
            .padding([2, 12])
    };
    let navigator = row![
        step(
            crate::ui::icons::themed_arrow_left(12.0),
            state.selected.checked_sub(1)
        ),
        Space::new().width(Fill),
        text_input("", &state.page_text)
            .on_input(|s| msg(PdfDialogMsg::ImportPageText(s)))
            .size(11)
            .padding([3, 6])
            .width(Length::Fixed(48.0))
            .style(field_style),
        text(format!("/ {count}")).size(11).style(muted_style),
        Space::new().width(Fill),
        step(
            crate::ui::icons::themed_arrow_right(12.0),
            (state.selected + 1 < count).then_some(state.selected + 1),
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let page = card(
        t!("Pages").into_owned(),
        column![
            container(preview)
                .padding(8)
                .height(Length::Fixed(300.0))
                .width(Fill)
                .style(|_: &Theme| container::Style {
                    background: Some(Background::Color(iced::Color::WHITE)),
                    border: Border {
                        width: 0.0,
                        radius: 6.0.into(),
                        color: iced::Color::TRANSPARENT
                    },
                    ..Default::default()
                }),
            navigator,
            row![
                text(crate::tf!(
                    "Page size: {size}",
                    size = state.page_size.clone()
                ))
                .size(11)
                .style(muted_style),
                Space::new().width(Fill),
                text(crate::tf!(
                    "PDF scale: {scale}:1",
                    scale = state.scale.trim()
                ))
                .size(11)
                .style(muted_style),
            ],
        ]
        .spacing(8),
    );

    let placement = pdf_placement_card(state);
    let (content, layers, options) = settings_cards(&state.settings);
    let right = scrollable(column![placement, content, layers, options].spacing(8)).height(Fill);
    let body = row![
        container(page).width(Length::FillPortion(1)),
        container(right).width(Length::FillPortion(1)),
    ]
    .spacing(10)
    .height(Length::Fixed(420.0));

    let more = button(text(t!("Options...")).size(11))
        .on_press(msg(PdfDialogMsg::Options))
        .style(button_style(false))
        .padding([5, 12]);
    column![
        file,
        body,
        footer(
            "import",
            Some(more.into()),
            t!("Import"),
            PdfDialogMsg::ImportOk
        )
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

fn pdf_placement_card(state: &PdfImportFileState) -> Element<'_, Message> {
    card(
        t!("Placement").into_owned(),
        column![
            row![
                text(t!("Insertion point")).size(11).width(Fill),
                chip(
                    t!("On screen").into_owned(),
                    state.insert_on_screen,
                    msg(PdfDialogMsg::ImportInsertOnScreen(!state.insert_on_screen))
                ),
            ]
            .align_y(iced::Center),
            field(
                crate::entities::entry::EntryKind::Scalar,
                t!("Scale").into_owned(),
                &state.scale,
                true,
                60.0,
                |s| msg(PdfDialogMsg::ImportScale(s))
            ),
            row![
                text(t!("Rotation"))
                    .size(11)
                    .style(muted_style)
                    .width(Length::Fixed(60.0)),
                segmented(
                    RotationChoice::ALL
                        .iter()
                        .map(|r| (*r, format!("{}\u{b0}", r.0)))
                        .collect(),
                    state.rotation,
                    PdfDialogMsg::ImportRotation,
                ),
            ]
            .spacing(6)
            .align_y(iced::Center),
        ]
        .spacing(8),
    )
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod attach_auto_tests;
