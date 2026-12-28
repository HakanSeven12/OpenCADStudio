//! The Quick Access Toolbar: the items the user chose (`RibbonLayout::qat`),
//! each drawn by its kind, with the customize button at the end.

use std::cell::RefCell;
use std::rc::Rc;

use rustc_hash::FxHashMap as HashMap;

use iced::widget::tooltip::Position as TipPos;
use iced::widget::{button, container, row, text, Space};
use iced::{Background, Element, Fill, Length, Theme};

use super::layout::{QatBuiltin, QatItem};
use super::ribbon_menu::{check_row, fit_width, menu_on_right_press, MenuTarget};
use super::widgets::{
    combo_btn_style, layer_combo_face, qat_split_part_style, quick_access_btn,
    render_history_control, split_outline, top_hist_btn_style, CENTER_LAYER_COMBO, DIM_LAYER_COMBO,
    LAYER_COMBO_ID, MLEADER_LAYER_COMBO, PROP_COLOR_ID, PROP_LINETYPE_ID, PROP_LW_ID, SMALL_ICON,
    TEXT_LAYER_COMBO, TOP_HIST_GAP,
};
use super::{Ribbon, REDO_HISTORY_ID, UNDO_HISTORY_ID};
use crate::modules::IconKind;
use crate::ui::icons;
use crate::ui::message::Message;
use crate::ui::messages::PanelsMsg;
use crate::ui::messages::TabMsg;
use crate::ui::style::{chrome, ribbon_metrics as metrics};
use crate::ui::wrap_bar::PosReport;

/// The layer combo in the toolbar; it opens the ribbon combo's list.
pub const QAT_LAYER_COMBO_ID: &str = "QAT_LAYER_COMBO";
/// The Switch Windows and User Interface menus.
pub const QAT_SWITCH_ID: &str = "QAT_SWITCH_WINDOWS";
pub const QAT_UI_ID: &str = "QAT_USER_INTERFACE";
/// The workspace list.
pub const QAT_WORKSPACE_ID: &str = "QAT_WORKSPACE";
/// What a workspace list offers under the workspaces: its label and the
/// command it runs (the status bar's gear offers them too).
pub fn workspace_actions() -> [(String, &'static str); 3] {
    [
        (crate::tr!("toolbar", "workspace-save-as"), "WSSAVE"),
        (crate::tr!("toolbar", "workspace-settings"), "WSSETTINGS"),
        (crate::tr!("toolbar", "workspace-customize"), "CUI"),
    ]
}
/// The customize button and its menu.
pub const QAT_CUSTOMIZE_ID: &str = "QAT_CUSTOMIZE";
/// A bar with a ▾ under it.
const CUSTOMIZE_ICON: &str = "M6 7h12 M8.5 11.5L12 15l3.5-3.5";
/// The customize button while some items have no room: a ».
const OVERFLOW_ICON: &str = "M6 7l5 5-5 5 M13 7l5 5-5 5";
/// Starts the dropdown id of a split item's list.
const SPLIT_PREFIX: &str = "qat:";
/// Two overlapping windows.
const SWITCH_WINDOWS_ICON: &str = "M3 5h12v10H3z M9 9h12v10H9z";
/// A window with a bar along its top and a side bar.
const USER_INTERFACE_ICON: &str = "M3 4h18v16H3z M3 9h18 M8 9v11";

/// A ribbon list the toolbar can hold.
struct QatList {
    control: QatBuiltin,
    /// Its id on the toolbar.
    id: &'static str,
    /// The ribbon list whose dropdown it opens.
    source: &'static str,
    /// Its name, as its tooltip shows.
    name: fn() -> String,
}

/// The ribbon lists the toolbar can hold.
static LISTS: [QatList; 12] = {
    const fn list(
        control: QatBuiltin,
        id: &'static str,
        source: &'static str,
        name: fn() -> String,
    ) -> QatList {
        QatList {
            control,
            id,
            source,
            name,
        }
    }
    [
        list(
            QatBuiltin::LayerCombo,
            QAT_LAYER_COMBO_ID,
            LAYER_COMBO_ID,
            || crate::t!("Layer").into_owned(),
        ),
        list(QatBuiltin::Color, "QAT_COLOR", PROP_COLOR_ID, || {
            crate::t!("Color").into_owned()
        }),
        list(
            QatBuiltin::Linetype,
            "QAT_LINETYPE",
            PROP_LINETYPE_ID,
            || crate::t!("Linetype").into_owned(),
        ),
        list(QatBuiltin::Lineweight, "QAT_LINEWEIGHT", PROP_LW_ID, || {
            crate::t!("Lineweight").into_owned()
        }),
        list(
            QatBuiltin::TextStyle,
            "QAT_TEXT_STYLE",
            "TEXT_STYLE_COMBO",
            || crate::t!("Text Style").into_owned(),
        ),
        list(
            QatBuiltin::DimStyle,
            "QAT_DIM_STYLE",
            "DIM_STYLE_COMBO",
            || crate::t!("Dimension Style").into_owned(),
        ),
        list(
            QatBuiltin::MleaderStyle,
            "QAT_MLEADER_STYLE",
            "MLEADER_STYLE_COMBO",
            || crate::t!("Multileader Style").into_owned(),
        ),
        list(
            QatBuiltin::TableStyle,
            "QAT_TABLE_STYLE",
            "TABLE_STYLE_COMBO",
            || crate::t!("Table Style").into_owned(),
        ),
        list(
            QatBuiltin::DimLayer,
            "QAT_DIM_LAYER",
            DIM_LAYER_COMBO,
            || crate::t!("Dimension Layer").into_owned(),
        ),
        list(
            QatBuiltin::MleaderLayer,
            "QAT_MLEADER_LAYER",
            MLEADER_LAYER_COMBO,
            || crate::t!("Multileader Layer").into_owned(),
        ),
        list(
            QatBuiltin::CenterLayer,
            "QAT_CENTER_LAYER",
            CENTER_LAYER_COMBO,
            || crate::tr!("ribbon-menu", "center-layer"),
        ),
        list(
            QatBuiltin::TextLayer,
            "QAT_TEXT_LAYER",
            TEXT_LAYER_COMBO,
            || crate::t!("Text Layer").into_owned(),
        ),
    ]
};

fn list_of(control: QatBuiltin) -> Option<&'static QatList> {
    LISTS.iter().find(|list| list.control == control)
}

/// The toolbar id and the ribbon list of `control`, if it is a list.
pub(super) fn list_ids(control: QatBuiltin) -> Option<(&'static str, &'static str)> {
    list_of(control).map(|list| (list.id, list.source))
}

/// The ribbon list the toolbar list `id` opens, if it is one.
pub fn list_source(id: &str) -> Option<&'static str> {
    // A toolbar's copy of a list: `<list id>#<toolbar>`.
    let id = id.split_once('#').map_or(id, |(list, _)| list);
    LISTS
        .iter()
        .find(|list| list.id == id)
        .map(|list| list.source)
}

/// The id the copy of `item` at `at` on the Quick Access Toolbar opens
/// by: `id` for the first, `id#qat<n>` for the n-th repeat.
pub(super) fn copy_id(id: &str, qat: &[QatItem], at: usize) -> String {
    let repeat = qat.get(at).map_or(0, |item| {
        qat[..at].iter().filter(|held| held.same(item)).count()
    });
    if repeat == 0 {
        id.to_string()
    } else {
        format!("{id}#qat{repeat}")
    }
}

/// The id the Quick Access Toolbar's copy of app list `kind` opens by,
/// as a toolbar's list does (`Msg::ListToggle`).
pub fn qat_app_list_id(kind: crate::ui::cui::ControlKind) -> String {
    crate::ui::toolbars::controls::control_id(kind, "qat")
}

/// The id of list `qat_id` on toolbar `toolbar`.
pub fn toolbar_list_id(qat_id: &str, toolbar: &str) -> String {
    format!("{qat_id}#{toolbar}")
}

use crate::ui::prefs::QAT_LAYER_WIDTH_MAX;

/// The narrowest a list on the toolbar can be set.
const QAT_LIST_MIN_W: u16 = 40;

/// The own width of a control on the toolbar; `None` for a button.
fn list_width(control: QatBuiltin) -> Option<f32> {
    match control {
        QatBuiltin::Undo
        | QatBuiltin::Redo
        | QatBuiltin::SwitchWindows
        | QatBuiltin::UserInterface => None,
        QatBuiltin::LayerCombo => Some(metrics::QAT_COMBO_W),
        QatBuiltin::Color | QatBuiltin::Linetype | QatBuiltin::Lineweight => {
            Some(metrics::QAT_PROP_COMBO_W)
        }
        QatBuiltin::Workspace => Some(metrics::QAT_WORKSPACE_W),
        _ => Some(metrics::QAT_STYLE_COMBO_W),
    }
}

/// The picture of a list shown as a button (a toolbar docked at a side):
/// the icon of the command that manages what it lists.
fn list_icon(control: QatBuiltin) -> Option<&'static [u8]> {
    let command = match control {
        QatBuiltin::LayerCombo
        | QatBuiltin::DimLayer
        | QatBuiltin::MleaderLayer
        | QatBuiltin::CenterLayer
        | QatBuiltin::TextLayer => "LAYER",
        QatBuiltin::Color => "COLOR",
        QatBuiltin::Linetype => "LINETYPE",
        QatBuiltin::Lineweight => "LWEIGHT",
        QatBuiltin::TextStyle => "STYLE",
        QatBuiltin::DimStyle => "DIMSTYLE",
        QatBuiltin::MleaderStyle => "MLEADERSTYLE",
        QatBuiltin::TableStyle => "TABLESTYLE",
        _ => return None,
    };
    crate::ui::command_table::command_icon(command)
}

/// The toolbar control copying the ribbon list `ribbon_id`, if the toolbar
/// can hold it.
pub(super) fn list_control(ribbon_id: &str) -> Option<QatBuiltin> {
    LISTS
        .iter()
        .find(|list| list.source == ribbon_id)
        .map(|list| list.control)
}

/// The name of the list `control` (empty if it is not one).
pub(super) fn list_name(control: QatBuiltin) -> String {
    list_of(control)
        .map(|list| (list.name)())
        .unwrap_or_default()
}

/// A ribbon list (`ribbon_id`) whose right-click offers to put it on the
/// toolbar or take it off.
pub(super) fn list_target<'a>(
    ribbon_id: &str,
    child: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    super::ribbon_menu::tool_target(list_control(ribbon_id).map(QatItem::Builtin), child)
}

/// What a command item shows.
#[derive(Clone, Copy)]
pub(super) enum FaceIcon {
    /// One of the toolbar's own chrome icons, tinted for the tab row.
    Chrome(&'static [u8]),
    /// A ribbon or menu icon, in its own colours.
    Tool(IconKind),
    /// No icon anywhere: the button shows the command name.
    Text,
}

/// A ribbon dropdown's item: command, label, icon.
pub(super) type DropdownItem = (&'static str, &'static str, IconKind);

/// What a command item of the toolbar is.
#[derive(Clone)]
pub(super) enum QatLook {
    /// A ribbon dropdown: its face runs the variant last chosen.
    Split {
        id: &'static str,
        label: &'static str,
        items: Rc<[DropdownItem]>,
        default: &'static str,
    },
    /// A plain button; greyed out and inert unless OCS has its command
    /// (`runs`).
    Plain { face: Face, runs: bool },
}

/// The command items' looks, for the language they were worked out in.
#[derive(Default)]
pub(super) struct QatCache {
    /// The language and the registered commands they were worked out with.
    generation: Option<(u64, u64)>,
    looks: HashMap<String, QatLook>,
}

/// The cache, as the ribbon holds it.
pub(super) type QatLooks = RefCell<QatCache>;

/// The icon and label of a command item.
#[derive(Clone)]
pub(super) struct Face {
    /// The label, localized, on one line.
    pub label: String,
    pub icon: FaceIcon,
}

/// Batch Plot's icon: the Layout tools' plot icon, as no ribbon button runs it.
static PLOT_ICON: &[u8] = include_bytes!("../../../../../assets/icons/plot.svg");

/// The toolbar's own file buttons keep the icons and labels they always had.
static FILE_FACES: [(&str, &[u8], &str); 6] = [
    ("QNEW", icons::DOC_NEW, "New"),
    ("OPEN", icons::FOLDER_OPEN, "Open"),
    ("SAVE", icons::SAVE, "Save"),
    ("QSAVE", icons::SAVE, "Save"),
    ("SAVEAS", icons::FILE_EXPORT, "Save As"),
    ("PRINT", icons::PRINT, "Print"),
];

impl Ribbon {
    /// The icon and label of the command item `cmd`: the toolbar's own file
    /// buttons first, then the ribbon button that runs it, then its menu-bar
    /// entry; with none of them its name.
    pub(super) fn command_face(&self, cmd: &str) -> Face {
        let cmd = cmd.trim();
        if let Some(&(_, icon, label)) = FILE_FACES
            .iter()
            .find(|(command, _, _)| command.eq_ignore_ascii_case(cmd))
        {
            return Face {
                label: crate::t!(label).into_owned(),
                icon: FaceIcon::Chrome(icon),
            };
        }
        if let Some((label, icon)) = crate::ui::user_commands::face(cmd) {
            return Face {
                label,
                icon: FaceIcon::Tool(IconKind::Svg(icon)),
            };
        }
        // Commands with no ribbon button take a fitting icon of their own.
        if cmd.eq_ignore_ascii_case("PUBLISH") {
            return Face {
                label: crate::tr!("ribbon-menu", "qat-batch-plot"),
                icon: FaceIcon::Tool(IconKind::Svg(PLOT_ICON)),
            };
        }
        if cmd.eq_ignore_ascii_case("PREVIEW") {
            return Face {
                label: crate::tr!("ribbon-menu", "qat-plot-preview"),
                icon: FaceIcon::Chrome(icons::PREVIEW),
            };
        }
        if let Some((label, icon)) = self.ribbon_face(cmd) {
            return Face {
                label: crate::t!(label).replace('\n', " "),
                icon: FaceIcon::Tool(icon),
            };
        }
        if let Some((label, icon)) = crate::ui::menu_bar::entry_for_line(self.menu_set.menus(), cmd)
        {
            // A menu entry with no picture of its own (File > Close) takes
            // the command's registered icon.
            let icon = icon.or_else(|| crate::ui::command_table::command_icon(cmd));
            return Face {
                label: label.trim_end_matches('.').to_string(),
                icon: icon.map_or(FaceIcon::Text, |icon| FaceIcon::Tool(IconKind::Svg(icon))),
            };
        }
        if let Some(icon) = crate::ui::command_table::command_icon(cmd) {
            return Face {
                label: cmd.to_string(),
                icon: FaceIcon::Tool(IconKind::Svg(icon)),
            };
        }
        Face {
            label: cmd.to_string(),
            icon: FaceIcon::Text,
        }
    }

    /// What the command item `cmd` is: a split item for a ribbon dropdown,
    /// else a button with its face. Worked out once per command and kept
    /// until the language, the tabs or the commands of plugins and LISP
    /// files change, as it searches every tab and
    /// the menu bar.
    pub(super) fn qat_look(&self, cmd: &str) -> QatLook {
        let generation = (
            crate::i18n::language_generation(),
            crate::ui::runnable::generation(),
        );
        let key = cmd.trim().to_ascii_uppercase();
        {
            let mut cache = self.qat_cache.borrow_mut();
            if cache.generation != Some(generation) {
                cache.looks.clear();
                cache.generation = Some(generation);
            }
            if let Some(look) = cache.looks.get(&key) {
                return look.clone();
            }
        }
        let look = match self.ribbon_dropdown(cmd) {
            Some((id, label, items, default)) => QatLook::Split {
                id,
                label,
                items: items.into(),
                default,
            },
            None => QatLook::Plain {
                face: self.command_face(cmd),
                // A ribbon button's command works even when it is not a
                // registered command (`_SSMTOGGLE`, `DIMEDIT;O`, plugins').
                runs: crate::ui::runnable::runs(cmd) || self.ribbon_face(cmd).is_some(),
            },
        };
        self.qat_cache.borrow_mut().looks.insert(key, look.clone());
        look
    }

    /// Whether OCS runs what the Quick Access `item` stands for: a built-in
    /// control or a split item (a ribbon dropdown) always, a command when
    /// OCS has it.
    pub(super) fn item_runs(&self, item: &QatItem) -> bool {
        match item {
            QatItem::Command(cmd) => match self.qat_look(cmd) {
                QatLook::Split { .. } => true,
                QatLook::Plain { runs, .. } => runs,
            },
            QatItem::Builtin(_) | QatItem::Separator => true,
        }
    }

    /// Whether the customize menu lets `item` be ticked or unticked: a
    /// command OCS does not have yet is greyed out, as the menu bar has it,
    /// and cannot be added, but one already on the toolbar can come off.
    pub(super) fn can_toggle(&self, item: &QatItem) -> bool {
        self.layout.qat_has(item) || self.item_runs(item)
    }

    /// Forget the command items' looks: the tabs changed.
    pub(super) fn forget_qat_looks(&mut self) {
        self.qat_cache.get_mut().looks.clear();
    }

    /// The toolbar's items, left to right.
    pub(super) fn qat_items(
        &self,
        undo_count: usize,
        redo_count: usize,
    ) -> Vec<Element<'_, Message>> {
        // Right-clicked, an item offers to leave the toolbar.
        self.qat_item_views(&self.layout.qat, undo_count, redo_count)
            .into_iter()
            .enumerate()
            .map(|(index, item)| menu_on_right_press(MenuTarget::Qat(index), item))
            .collect()
    }

    /// The views of `qat`'s items, left to right, without their right-click.
    fn qat_item_views(
        &self,
        qat: &[QatItem],
        undo_count: usize,
        redo_count: usize,
    ) -> Vec<Element<'_, Message>> {
        qat.iter()
            .enumerate()
            .map(|(at, item)| {
                // A control added more than once: each copy opens its own list.
                let copy = |id: &str| copy_id(id, qat, at);
                match item {
                    QatItem::Command(cmd) => match self.qat_look(cmd) {
                        QatLook::Split {
                            id,
                            label,
                            items,
                            default,
                        } => self.qat_split(id, label, &items, default),
                        QatLook::Plain { face, runs } => quick_access_btn(face, cmd.clone(), runs),
                    },
                    QatItem::Builtin(QatBuiltin::Undo) => render_history_control(
                        "Undo",
                        &copy(UNDO_HISTORY_ID),
                        undo_count,
                        &self.open_dropdown,
                    ),
                    QatItem::Builtin(QatBuiltin::Redo) => render_history_control(
                        "Redo",
                        &copy(REDO_HISTORY_ID),
                        redo_count,
                        &self.open_dropdown,
                    ),
                    QatItem::Builtin(QatBuiltin::LayerCombo) => {
                        let id = copy(QAT_LAYER_COMBO_ID);
                        let anchor = super::keytips::quick_access_anchor(&id);
                        super::keytips::anchor_with(
                            move || anchor,
                            container(layer_combo_face(
                                &id,
                                &self.layer_infos,
                                &self.active_layer,
                                self.dropdown_open(&id),
                                self.qat_list_w(at, metrics::QAT_COMBO_W),
                                false,
                            ))
                            .padding([0.0, metrics::QAT_COMBO_MARGIN]),
                        )
                    }
                    QatItem::Builtin(QatBuiltin::SwitchWindows) => self.qat_menu_button(
                        QAT_SWITCH_ID,
                        SWITCH_WINDOWS_ICON,
                        crate::tr!("ribbon-menu", "switch-windows"),
                    ),
                    QatItem::Builtin(QatBuiltin::UserInterface) => self.qat_menu_button(
                        QAT_UI_ID,
                        USER_INTERFACE_ICON,
                        crate::tr!("ribbon-menu", "user-interface"),
                    ),
                    QatItem::Builtin(QatBuiltin::Workspace) => {
                        self.qat_workspace_button(self.qat_list_w(at, metrics::QAT_WORKSPACE_W))
                    }
                    QatItem::Builtin(
                        control @ (QatBuiltin::TextLayer
                        | QatBuiltin::TextFind
                        | QatBuiltin::TextHeight
                        | QatBuiltin::XrefFade),
                    ) => {
                        let kind = crate::ui::cui::qat::control_of(*control);
                        let element = self
                            .control_widget(kind, self.qat_list_w(at, metrics::QAT_STYLE_COMBO_W))
                            .unwrap_or_else(|| Space::new().into());
                        container(element)
                            .padding([0.0, metrics::QAT_COMBO_MARGIN])
                            .into()
                    }
                    QatItem::Builtin(
                        control @ (QatBuiltin::PlotStyle
                        | QatBuiltin::VisualStyle
                        | QatBuiltin::NamedView
                        | QatBuiltin::Ucs
                        | QatBuiltin::ViewportScale),
                    ) => self.qat_app_list(
                        &copy(&qat_app_list_id(crate::ui::cui::qat::control_of(*control))),
                        self.qat_list_w(at, metrics::QAT_STYLE_COMBO_W),
                    ),
                    QatItem::Builtin(control) => {
                        let width = list_width(*control).unwrap_or(metrics::QAT_STYLE_COMBO_W);
                        self.qat_list(*control, &copy, self.qat_list_w(at, width))
                    }
                    QatItem::Separator => separator(),
                }
            })
            .collect()
    }

    /// The lists on the Quick Access Toolbar the app fills from the drawing
    /// (`set_qat_lists`), in order.
    pub fn qat_app_kinds(&self) -> Vec<(crate::ui::cui::ControlKind, String)> {
        self.layout
            .qat
            .iter()
            .enumerate()
            .filter_map(|(at, item)| match item {
                QatItem::Builtin(
                    control @ (QatBuiltin::PlotStyle
                    | QatBuiltin::VisualStyle
                    | QatBuiltin::NamedView
                    | QatBuiltin::Ucs
                    | QatBuiltin::ViewportScale),
                ) => {
                    let kind = crate::ui::cui::qat::control_of(*control);
                    Some((kind, copy_id(&qat_app_list_id(kind), &self.layout.qat, at)))
                }
                _ => None,
            })
            .collect()
    }

    /// A list the app filled from the drawing (`set_qat_lists`), drawn as
    /// on a toolbar.
    fn qat_app_list(&self, id: &str, width: f32) -> Element<'_, Message> {
        let list = self
            .qat_lists
            .borrow()
            .iter()
            .find(|(list, _)| list.id == id)
            .cloned();
        let Some((list, open)) = list else {
            return Space::new().into();
        };
        container(crate::ui::toolbars::controls::list_control(
            list,
            open,
            width,
            false,
            crate::ui::cui::ButtonSize::Small,
        ))
        .padding([0.0, metrics::QAT_COMBO_MARGIN])
        .into()
    }

    /// The widths the customization file gives the toolbar's lists: each
    /// control's, in the toolbar's order; `None` for its own width.
    pub fn set_qat_widths(&mut self, widths: Vec<(QatBuiltin, Option<u16>)>) {
        self.qat_widths = widths;
    }

    /// The width set for the toolbar's item at `at`, if it is a list with one.
    fn qat_set_width(&self, at: usize) -> Option<f32> {
        let QatItem::Builtin(control) = self.layout.qat.get(at)? else {
            return None;
        };
        list_width(*control)?;
        let copy = self.layout.qat[..at]
            .iter()
            .filter(|item| **item == QatItem::Builtin(*control))
            .count();
        self.qat_widths
            .iter()
            .filter(|(held, _)| held == control)
            .nth(copy)
            .and_then(|(_, width)| *width)
            .map(|width| f32::from(width.clamp(QAT_LIST_MIN_W, QAT_LAYER_WIDTH_MAX)))
    }

    /// How much of their extra width the lists give up on a row of their
    /// own, for the widest to fit in `room`.
    pub(super) fn qat_row_give(&self, room: f32) -> f32 {
        let sets = self.layout.qat.iter().enumerate().filter_map(|(at, item)| {
            let QatItem::Builtin(control) = item else {
                return None;
            };
            Some((self.qat_set_width(at)?, list_width(*control)?))
        });
        sets.filter(|(set, own)| set > own)
            .map(|(set, own)| ((set - room) / (set - own)).clamp(0.0, 1.0))
            .fold(0.0, f32::max)
    }

    /// The width the toolbar's list at `at` is drawn with: the one set, less
    /// what it gives up where the title bar is short of room; `own` when
    /// none is set.
    fn qat_list_w(&self, at: usize, own: f32) -> f32 {
        self.qat_set_width(at)
            .map_or(own, |set| set - (set - own).max(0.0) * self.qat_give.get())
    }

    /// About how wide the toolbar's `item` is, until it is laid out.
    fn qat_item_estimate(item: &QatItem) -> f32 {
        match item {
            QatItem::Separator => 2.0 * metrics::QAT_SEPARATOR_MARGIN + 1.0,
            QatItem::Builtin(control) => list_width(*control)
                .map_or(metrics::QAT_MENU_BUTTON_W, |w| {
                    w + 2.0 * metrics::QAT_COMBO_MARGIN
                }),
            QatItem::Command(_) => metrics::QAT_BUTTON,
        }
    }

    /// How many of the toolbar's items the title bar holds in front of its
    /// overflow button, beside the logo, the window buttons, the search
    /// magnifier and a little of the drawing's name, and the width all of
    /// them take there (NaN while one was never laid out). `None` when not
    /// even the overflow button fits: the toolbar leaves the bar.
    pub(super) fn title_qat_fit(&self) -> (Option<usize>, f32) {
        let mut cells = self.qat_item_w.borrow_mut();
        cells.resize_with(self.layout.qat.len(), || {
            std::sync::Arc::new(std::sync::atomic::AtomicU32::new(f32::NAN.to_bits()))
        });
        let measured: Vec<f32> = cells
            .iter()
            .map(|w| f32::from_bits(w.load(std::sync::atomic::Ordering::Relaxed)))
            .collect();
        // A list with a width set is as wide as is set, not as it was laid
        // out: it gives way below.
        let mut extra = vec![0.0f32; measured.len()];
        let mut widths: Vec<f32> = measured
            .iter()
            .zip(&self.layout.qat)
            .enumerate()
            .map(|(at, (w, item))| {
                if let Some(set) = self.qat_set_width(at) {
                    let own = Self::qat_item_estimate(item);
                    let set = set + 2.0 * metrics::QAT_COMBO_MARGIN;
                    extra[at] = (set - own).max(0.0);
                    set
                } else if w.is_nan() {
                    Self::qat_item_estimate(item)
                } else {
                    *w
                }
            })
            .collect();
        let all = widths.len();
        let room = crate::ui::title_bar::start_room(self.win_w, super::search::MAGNIFIER_W)
            - super::app_menu::COMPACT_W
            - super::TAB_ROW_GAP;
        // Each item and the customize button keep a gap before the next.
        let row = |widths: &[f32]| {
            widths.iter().sum::<f32>()
                + widths.len() as f32 * TOP_HIST_GAP
                + metrics::QAT_CUSTOMIZE_W
        };
        // Lists set wider give their extra width up first, so that they push
        // no button out of the bar (#6051).
        let spare: f32 = extra.iter().sum();
        let give = if room.is_finite() && spare > 0.0 {
            ((row(&widths) - room) / spare).clamp(0.0, 1.0)
        } else {
            0.0
        };
        for (width, extra) in widths.iter_mut().zip(&extra) {
            *width -= extra * give;
        }
        self.qat_give.set(give);
        let row = |k: usize| row(&widths[..k]);
        let natural = if measured.iter().any(|w| w.is_nan()) {
            f32::NAN
        } else {
            row(all)
        };
        if !room.is_finite() || row(all) <= room {
            return (Some(all), natural);
        }
        let shown = (0..all).rev().find(|&k| row(k) <= room);
        (shown, natural)
    }

    /// The toolbar in the title bar: its first `shown` items, each
    /// measured, and the customize button, which also holds the rest.
    pub(super) fn qat_title_row(
        &self,
        is_start: bool,
        undo_count: usize,
        redo_count: usize,
        shown: usize,
    ) -> Element<'_, Message> {
        let cells = self.qat_item_w.borrow();
        let mut items: Vec<Element<'_, Message>> = self
            .qat_items(undo_count, redo_count)
            .into_iter()
            .zip(cells.iter())
            .take(shown)
            .enumerate()
            .map(|(i, (item, cell))| {
                PosReport::owned(format!("QAT_ITEM_{i}"), item)
                    .report_width(cell.clone(), 0.0)
                    .into()
            })
            .collect();
        let overflow = shown < self.layout.qat.len();
        *self.title_qat_overflow.borrow_mut() = overflow.then_some((shown, undo_count, redo_count));
        items.push(self.customize_button(overflow));
        let row: Element<'_, Message> = iced::widget::Row::with_children(items)
            .spacing(TOP_HIST_GAP)
            .align_y(iced::Center)
            .into();
        if is_start {
            iced::widget::stack![row, super::start_shield(chrome::bar)].into()
        } else {
            row
        }
    }

    /// The button at the end of the toolbar that opens its customize menu;
    /// with an `overflow` it shows a » and its menu also holds the items
    /// the toolbar has no room for.
    fn customize_button(&self, overflow: bool) -> Element<'_, Message> {
        let open = self.open_dropdown.as_deref() == Some(QAT_CUSTOMIZE_ID);
        let btn = button(
            container(icons::line_icon(
                if overflow {
                    OVERFLOW_ICON
                } else {
                    CUSTOMIZE_ICON
                },
                metrics::STRIP_ICON,
            ))
            .center_x(Fill)
            .center_y(Fill),
        )
        .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
            QAT_CUSTOMIZE_ID.to_string(),
        )))
        .style(move |theme: &Theme, status| top_hist_btn_style(theme, true, open, status))
        .width(Length::Fixed(metrics::QAT_CUSTOMIZE_W))
        .height(metrics::QAT_BUTTON)
        .padding(0);
        let btn = tipped(btn, crate::tr!("ribbon-menu", "customize-qat"), open);
        PosReport::new(QAT_CUSTOMIZE_ID, btn).into()
    }

    /// The customize menu, while open: what the toolbar
    /// holds, the menu bar and where the toolbar shows.
    pub fn qat_customize_overlay(
        &self,
        win: (f32, f32),
        show_menu_bar: bool,
        ribbon_closed: bool,
    ) -> Option<Element<'_, Message>> {
        match self.open_dropdown.as_deref()? {
            QAT_CUSTOMIZE_ID => Some(self.customize_menu(win, show_menu_bar, ribbon_closed)),
            _ => None,
        }
    }

    fn customize_menu(
        &self,
        win: (f32, f32),
        show_menu_bar: bool,
        ribbon_closed: bool,
    ) -> Element<'_, Message> {
        let title = crate::tr!("ribbon-menu", "customize-qat");
        let more = crate::tr!("ribbon-menu", "more-commands");
        let menu_bar = if show_menu_bar {
            crate::tr!("ribbon-menu", "hide-menu-bar")
        } else {
            crate::tr!("ribbon-menu", "show-menu-bar")
        };
        // The toolbar stays when the ribbon is closed, so it is where the
        // ribbon comes back from (#4543).
        let ribbon = if ribbon_closed {
            crate::tr!("ribbon-menu", "show-ribbon")
        } else {
            crate::tr!("ribbon-menu", "close-ribbon")
        };
        let below = self.layout.qat_position == super::QatPosition::BelowRibbon;
        let place = if below {
            crate::tr!("ribbon-menu", "show-above")
        } else {
            crate::tr!("ribbon-menu", "show-below")
        };
        let standard = standard_items();
        let width = fit_width(standard.iter().map(|(label, _)| label.as_str()).chain([
            title.as_str(),
            more.as_str(),
            menu_bar.as_str(),
            ribbon.as_str(),
            place.as_str(),
        ]));
        use crate::ui::dropdown_list::{DropdownList, DropdownRow};
        let mut items: Vec<DropdownRow<'_, Message>> = Vec::new();
        // The items the title bar has no room for, as a toolbar of their own.
        if let Some((shown, undo, redo)) = *self.title_qat_overflow.borrow() {
            let rest: Vec<Element<'_, Message>> =
                self.qat_items(undo, redo).into_iter().skip(shown).collect();
            items.push(DropdownRow::header(
                container(
                    iced::widget::Row::with_children(rest)
                        .spacing(TOP_HIST_GAP)
                        .align_y(iced::Center)
                        .wrap(),
                )
                .padding(metrics::QAT_ROW_PAD),
            ));
            items.push(DropdownRow::header(menu_separator()));
        }
        items.push(DropdownRow::header(menu_header(title)));
        items.extend(standard.into_iter().map(|(label, item)| {
            let checked = self.layout.qat_has(&item);
            let on_press = self
                .can_toggle(&item)
                .then(|| Message::RibbonQat(QatMsg::Toggle(item)));
            let el: Element<'_, Message> =
                check_row(label.clone(), checked, on_press.clone()).into();
            if let Some(msg) = on_press {
                DropdownRow::item(el, label, msg)
            } else {
                DropdownRow::header(el)
            }
        }));
        items.push(DropdownRow::header(menu_separator()));
        let more_msg = Message::RibbonQat(QatMsg::MoreCommands);
        items.push(DropdownRow::item(
            check_row(more.clone(), false, Some(more_msg.clone())),
            more,
            more_msg,
        ));
        let mb_msg = Message::RibbonMenu(super::RibbonMenuMsg::ShowMenuBar(!show_menu_bar));
        items.push(DropdownRow::item(
            check_row(menu_bar.clone(), false, Some(mb_msg.clone())),
            menu_bar,
            mb_msg,
        ));
        let ribbon_msg = Message::RibbonMenu(super::RibbonMenuMsg::ShowRibbon(ribbon_closed));
        items.push(DropdownRow::item(
            check_row(ribbon.clone(), false, Some(ribbon_msg.clone())),
            ribbon,
            ribbon_msg,
        ));
        let place_el = place_row(place.clone(), below, ribbon_closed);
        if ribbon_closed {
            items.push(DropdownRow::header(place_el));
        } else {
            items.push(DropdownRow::item(
                place_el,
                place,
                Message::RibbonQat(QatMsg::SetPosition(place_after(below))),
            ));
        }
        let list =
            DropdownList::new(items).on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        let panel = container(list)
            .style(crate::ui::kit::menu::frame_style)
            .padding(icons::hairline())
            .width(Length::Fixed(width));
        self.place_dropdown(QAT_CUSTOMIZE_ID, panel.into(), width, win.0)
    }

    /// The toolbar as one flow that wraps.
    pub(super) fn qat_row(
        &self,
        is_start: bool,
        undo_count: usize,
        redo_count: usize,
    ) -> Element<'_, Message> {
        let row: Element<'_, Message> = iced::widget::Row::with_children(
            self.qat_items(undo_count, redo_count)
                .into_iter()
                .chain(std::iter::once(self.customize_button(false))),
        )
        .spacing(TOP_HIST_GAP)
        .align_y(iced::Center)
        .wrap()
        .vertical_spacing(0.0)
        .into();
        // The Start tab has no drawing: the whole toolbar fades, as the
        // tabs do, and takes no clicks.
        if is_start {
            iced::widget::stack![row, super::start_shield(chrome::bar)].into()
        } else {
            row
        }
    }

    /// The toolbar in its own row below the ribbon: `bar` coloured, its
    /// items centred in it, with a line of `page` on top when `line`.
    /// Right-clicked on its empty space it offers to move back up.
    pub(super) fn qat_below_row(
        &self,
        is_start: bool,
        undo_count: usize,
        redo_count: usize,
        line: bool,
    ) -> Element<'_, Message> {
        let bar = container(self.qat_row(is_start, undo_count, redo_count))
            .center_y(metrics::QAT_ROW_H)
            .padding([0.0, metrics::QAT_ROW_PAD])
            .width(Fill)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(chrome::bar(theme))),
                ..Default::default()
            });
        let bar: Element<'_, Message> = if line {
            iced::widget::column![
                container(Space::new().width(Fill).height(icons::hairline())).style(
                    |theme: &Theme| container::Style {
                        background: Some(Background::Color(chrome::page(theme))),
                        ..Default::default()
                    }
                ),
                bar
            ]
            .into()
        } else {
            bar.into()
        };
        menu_on_right_press(MenuTarget::TabRow, bar)
    }

    /// The command the face of the split item `id` runs: the one last
    /// chosen from its list, else the dropdown's default.
    pub(super) fn qat_face_command(
        &self,
        id: &str,
        items: &[(&'static str, &'static str, IconKind)],
        default: &'static str,
    ) -> &'static str {
        self.layout
            .qat_faces
            .get(id)
            .and_then(|chosen| items.iter().find(|(cmd, _, _)| cmd == chosen))
            .map_or(default, |(cmd, _, _)| *cmd)
    }

    /// A split item: its face runs the variant last chosen, its arrow opens
    /// the list the ribbon dropdown `id` shows.
    fn qat_split(
        &self,
        id: &'static str,
        label: &'static str,
        items: &[(&'static str, &'static str, IconKind)],
        default: &'static str,
    ) -> Element<'_, Message> {
        let face_cmd = self.qat_face_command(id, items, default);
        let (face_label, face_icon_kind) = items
            .iter()
            .find(|(cmd, _, _)| *cmd == face_cmd)
            .map_or((label, None), |(_, label, icon)| (*label, Some(*icon)));
        let open_id = split_dropdown_id(id);
        let open = self.open_dropdown.as_deref() == Some(open_id.as_str());
        let face = Face {
            label: crate::t!(face_label).into_owned(),
            icon: face_icon_kind.map_or(FaceIcon::Text, FaceIcon::Tool),
        };
        let face_btn = button(
            container(face_icon(&face, SMALL_ICON, true))
                .center_x(Fill)
                .center_y(Fill),
        )
        .on_press(Message::MenuCommand(face_cmd.to_string()))
        .style(move |theme: &Theme, status| qat_split_part_style(theme, true, open, status))
        .width(Length::Fixed(metrics::QAT_BUTTON))
        .height(metrics::QAT_BUTTON)
        .padding(0);
        let face_btn = crate::ui::kit::tooltip_gap(
            face_btn,
            command_tip(&face.label, face_cmd),
            TipPos::Bottom,
            crate::ui::style::ribbon_metrics::TIP_GAP,
        );
        let arrow = button(
            container(icons::dropdown_arrow())
                .center_x(Fill)
                .center_y(Fill),
        )
        .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
            open_id.clone(),
        )))
        .style(move |theme: &Theme, status| qat_split_part_style(theme, true, open, status))
        .width(Length::Fixed(metrics::QAT_SPLIT_ARROW_W))
        .height(metrics::QAT_BUTTON)
        .padding(0);
        let arrow = crate::ui::kit::tooltip_gap(
            arrow,
            crate::t!(label).replace('\n', " "),
            TipPos::Bottom,
            crate::ui::style::ribbon_metrics::TIP_GAP,
        );
        let parts: Element<'_, Message> = row![face_btn, arrow].into();
        let parts = split_outline(parts);
        let anchor = super::keytips::quick_access_anchor(id);
        super::keytips::anchor_with(move || anchor, PosReport::owned(open_id, parts))
    }

    /// A ribbon list on the toolbar (`control`): its current value, with
    /// the colour of a colour or layer, opening the ribbon list's dropdown.
    fn qat_list(
        &self,
        control: QatBuiltin,
        copy: &dyn Fn(&str) -> String,
        width: f32,
    ) -> Element<'_, Message> {
        let Some((id, _)) = list_ids(control) else {
            return Space::new().into();
        };
        let id = copy(id);
        let anchor = super::keytips::quick_access_anchor(&id);
        super::keytips::anchor_with(
            move || anchor,
            container(self.list_face(control, &id, width))
                .padding([0.0, metrics::QAT_COMBO_MARGIN]),
        )
    }

    /// A list's face (`control`) reporting its bounds as `id`: its current
    /// value, with the colour of a colour or layer, opening the list.
    fn list_face(&self, control: QatBuiltin, id: &str, width: f32) -> Element<'_, Message> {
        let layer = |name: &str| {
            let label = if name.is_empty() {
                crate::t!("Use Current").into_owned()
            } else {
                name.to_string()
            };
            (label, Some(self.layer_color(name)))
        };
        use crate::modules::StyleKey;
        let style = |key| self.style_context().shown_for(key).to_string();
        let (label, swatch) = match control {
            QatBuiltin::Color => {
                // ByLayer shows the current layer's colour, as on the ribbon.
                let swatch = super::layer_color(&self.layer_infos, &self.active_layer)
                    .filter(|_| self.active_color == document::types::Color::ByLayer)
                    .unwrap_or_else(|| {
                        crate::ui::properties::acad_color_display(self.active_color).0
                    });
                (
                    crate::ui::color_select::color_display_name(self.active_color),
                    Some(Some(swatch)),
                )
            }
            QatBuiltin::Linetype => (
                crate::ui::properties::linetype_display_name(&self.active_linetype),
                None,
            ),
            QatBuiltin::Lineweight => (
                crate::ui::properties::LwItem(self.active_lineweight).to_string(),
                None,
            ),
            QatBuiltin::TextStyle => (style(StyleKey::TextStyle), None),
            QatBuiltin::DimStyle => (style(StyleKey::DimStyle), None),
            QatBuiltin::MleaderStyle => (style(StyleKey::MLeaderStyle), None),
            QatBuiltin::TableStyle => (self.active_table_style.clone(), None),
            QatBuiltin::DimLayer => layer(&self.dim_layer),
            QatBuiltin::MleaderLayer => layer(&self.mleader_layer),
            QatBuiltin::CenterLayer => layer(&self.center_layer),
            QatBuiltin::TextLayer => layer(&self.text_layer),
            // Drawn by `qat_items` with their own faces.
            QatBuiltin::Undo
            | QatBuiltin::Redo
            | QatBuiltin::LayerCombo
            | QatBuiltin::SwitchWindows
            | QatBuiltin::UserInterface
            | QatBuiltin::Workspace
            | QatBuiltin::PlotStyle
            | QatBuiltin::VisualStyle
            | QatBuiltin::NamedView
            | QatBuiltin::Ucs
            | QatBuiltin::ViewportScale
            | QatBuiltin::TextFind
            | QatBuiltin::TextHeight
            | QatBuiltin::XrefFade => return Space::new().into(),
        };
        let open = self.dropdown_open(id);
        // A layer list shows its layer's colour, or a blank for Use Current.
        let swatch: Element<'_, Message> = match swatch {
            Some(Some(color)) => container(Space::new())
                .width(metrics::QAT_COMBO_SWATCH)
                .height(metrics::QAT_COMBO_SWATCH)
                .style(move |theme: &Theme| container::Style {
                    background: Some(Background::Color(color)),
                    border: iced::Border {
                        color: chrome::border(theme),
                        width: icons::hairline(),
                        radius: 1.0.into(),
                    },
                    ..Default::default()
                })
                .into(),
            Some(None) => Space::new()
                .width(metrics::QAT_COMBO_SWATCH)
                .height(metrics::QAT_COMBO_SWATCH)
                .into(),
            None => Space::new().width(0).into(),
        };
        let btn = super::widgets::list_box(
            vec![swatch],
            super::widgets::list_label(label, false),
            open,
            width,
        )
        .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
            id.to_string(),
        )));
        let btn = tipped(btn, list_name(control), open);
        PosReport::owned(id.to_string(), btn).into()
    }

    /// The Undo (`undo`) or Redo split button on toolbar `toolbar`, its
    /// list the Quick Access Toolbar's.
    pub fn toolbar_history(&self, undo: bool, toolbar: &str, count: usize) -> Element<'_, Message> {
        let (label, base) = if undo {
            ("Undo", UNDO_HISTORY_ID)
        } else {
            ("Redo", REDO_HISTORY_ID)
        };
        render_history_control(
            label,
            &format!("{base}#{toolbar}"),
            count,
            &self.open_dropdown,
        )
    }

    /// A list `control` on toolbar `toolbar`: the ribbon list's face, opening
    /// the same list; `vertical` (a toolbar docked left or right) shows it
    /// as a button with the list's picture instead.
    pub fn toolbar_list(
        &self,
        control: QatBuiltin,
        toolbar: &str,
        width: f32,
        vertical: bool,
    ) -> Element<'_, Message> {
        let Some((qat_id, _)) = list_ids(control) else {
            return Space::new().into();
        };
        let id = toolbar_list_id(qat_id, toolbar);
        if vertical {
            let open = self.dropdown_open(&id);
            let side = crate::ui::style::toolbar_metrics::button(crate::ui::cui::ButtonSize::Small);
            let face: Element<'_, Message> = match list_icon(control) {
                Some(bytes) => icons::tool(bytes, SMALL_ICON),
                None => text(list_name(control).chars().take(2).collect::<String>())
                    .size(10)
                    .into(),
            };
            let btn = button(container(face).center_x(Fill).center_y(Fill))
                .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(id.clone())))
                .style(move |theme: &Theme, status| combo_btn_style(theme, open, status, 3.0))
                .padding(0)
                .width(Length::Fixed(side))
                .height(Length::Fixed(side));
            let btn = tipped(btn, list_name(control), open);
            return PosReport::owned(id, btn).into();
        }
        if control == QatBuiltin::LayerCombo {
            return layer_combo_face(
                &id,
                &self.layer_infos,
                &self.active_layer,
                self.dropdown_open(&id),
                width,
                false,
            );
        }
        self.list_face(control, &id, width)
    }

    /// An icon with a ▾ that opens the menu `id`.
    fn qat_menu_button(
        &self,
        id: &'static str,
        icon: &'static str,
        tip: String,
    ) -> Element<'_, Message> {
        let open = self.dropdown_open(id);
        let btn = button(
            row![icons::line_icon(icon, SMALL_ICON), icons::dropdown_arrow()]
                .spacing(metrics::QAT_ARROW_GAP)
                .align_y(iced::Center),
        )
        .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
            id.to_string(),
        )))
        .style(move |theme: &Theme, status| top_hist_btn_style(theme, true, open, status))
        .width(Length::Fixed(metrics::QAT_MENU_BUTTON_W))
        .height(metrics::QAT_BUTTON)
        .padding([0.0, metrics::SMALL_PAD]);
        let btn = tipped(btn, tip, open);
        let anchor = super::keytips::quick_access_anchor(id);
        super::keytips::anchor_with(move || anchor, PosReport::new(id, btn))
    }

    /// The Interface Settings button, right of the search box wherever that
    /// stands: a toolbar button that opens the popover under it.
    pub fn interface_settings_button(&self) -> Element<'_, Message> {
        use crate::ui::interface_settings::{InterfaceMsg, INTERFACE_SETTINGS_ID};
        let open = self.open_dropdown.as_deref() == Some(INTERFACE_SETTINGS_ID);
        let btn = button(container(icons::line_icon(USER_INTERFACE_ICON, SMALL_ICON)).center(Fill))
            .on_press(Message::Interface(InterfaceMsg::Toggle))
            .style(move |theme: &Theme, status| top_hist_btn_style(theme, true, open, status))
            .width(Length::Fixed(metrics::QAT_BUTTON))
            .height(metrics::QAT_BUTTON)
            .padding(0);
        let btn = tipped(btn, crate::tr!("interface-settings", "title"), open);
        PosReport::new(INTERFACE_SETTINGS_ID, btn).into()
    }

    /// The open Quick Access list or menu `open_id`, if it is one: a split
    /// item's variants, the layer list, the open drawings or the user
    /// interface switches. None of them opens on the Start tab.
    pub(super) fn qat_overlay(
        &self,
        open_id: &str,
        win: (f32, f32),
        is_start: bool,
        drawings: &[(usize, String, bool)],
    ) -> Option<Element<'_, Message>> {
        // The Start tab has no drawing: none of them opens there.
        if is_start {
            return None;
        }
        if let Some(id) = open_id.strip_prefix(SPLIT_PREFIX) {
            let (id, _, items, default) = self.ribbon_dropdown(id)?;
            let current = self.qat_face_command(id, items, default);
            let (panel, width) =
                super::dropdown_list(id, items, &self.breaks_of(id), current, |cmd| {
                    Message::RibbonQat(QatMsg::Pick {
                        item: id.to_string(),
                        cmd,
                    })
                });
            return Some(self.place_dropdown(open_id, panel, width, win.0));
        }
        match open_id {
            QAT_SWITCH_ID => {
                let rows: Vec<(String, bool, Option<Message>)> = drawings
                    .iter()
                    .map(|(index, name, current)| {
                        (
                            name.clone(),
                            *current,
                            Some(Message::Tab(TabMsg::Switch(*index))),
                        )
                    })
                    .collect();
                let rows = if rows.is_empty() {
                    vec![(crate::tr!("ribbon-menu", "no-open-drawings"), false, None)]
                } else {
                    rows
                };
                Some(self.qat_menu(QAT_SWITCH_ID, rows, win))
            }
            QAT_UI_ID => {
                let rows = [
                    (
                        crate::tr!("ribbon-menu", "viewcube"),
                        "NAVVCUBE",
                        self.show_viewcube,
                    ),
                    (
                        crate::tr!("ribbon-menu", "ucs-icon"),
                        "UCSICON",
                        self.show_ucs_icon,
                    ),
                    (
                        crate::tr!("ribbon-menu", "file-tabs"),
                        "FILETAB",
                        self.show_file_tabs,
                    ),
                    (
                        crate::tr!("ribbon-menu", "layout-tabs"),
                        "LAYOUTTAB",
                        self.show_layout_tabs,
                    ),
                    (
                        crate::tr!("ribbon-menu", "command-line"),
                        if self.command_line_hidden {
                            "COMMANDLINE"
                        } else {
                            "COMMANDLINEHIDE"
                        },
                        !self.command_line_hidden,
                    ),
                    (
                        crate::tr!("ribbon-menu", "status-bar"),
                        if self.status_bar_hidden {
                            "STATUSBAR 1"
                        } else {
                            "STATUSBAR 0"
                        },
                        !self.status_bar_hidden,
                    ),
                ]
                .into_iter()
                .map(|(label, cmd, on)| {
                    let on_press = crate::ui::runnable::runs(cmd)
                        .then(|| Message::MenuCommand(cmd.to_string()));
                    (label, on, on_press)
                })
                .collect();
                Some(self.qat_menu(QAT_UI_ID, rows, win))
            }
            QAT_WORKSPACE_ID => {
                let mut rows: Vec<(String, bool, Option<Message>)> = self
                    .workspaces
                    .iter()
                    .map(|ws| {
                        if ws.is_separator() {
                            return (String::new(), false, None);
                        }
                        (
                            ws.title.clone(),
                            ws.name.eq_ignore_ascii_case(&self.current_workspace),
                            Some(Message::MenuCommand(format!("WSCURRENT {}", ws.name))),
                        )
                    })
                    .collect();
                // A line between the workspaces and what follows them.
                rows.push((String::new(), false, None));
                for (label, command) in workspace_actions() {
                    rows.push((
                        format!("{label}\u{2026}"),
                        false,
                        Some(Message::MenuCommand(command.to_string())),
                    ));
                }
                Some(self.qat_menu(QAT_WORKSPACE_ID, rows, win))
            }
            _ => None,
        }
    }

    /// The workspace list's button: the workspace in use, and ▾.
    fn qat_workspace_button(&self, width: f32) -> Element<'_, Message> {
        let id = QAT_WORKSPACE_ID;
        let open = self.dropdown_open(id);
        let title = self
            .workspaces
            .iter()
            .find(|ws| ws.name.eq_ignore_ascii_case(&self.current_workspace))
            .map_or_else(|| self.current_workspace.clone(), |ws| ws.title.clone());
        // A list like the others.
        let btn = super::widgets::list_box(
            Vec::new(),
            super::widgets::list_label(title, false),
            open,
            width,
        )
        .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
            id.to_string(),
        )));
        let btn = tipped(btn, crate::tr!("toolbar", "workspace-switch"), open);
        let anchor = super::keytips::quick_access_anchor(id);
        super::keytips::anchor_with(
            move || anchor,
            container(PosReport::new(id, btn)).padding([0.0, metrics::QAT_COMBO_MARGIN]),
        )
    }

    /// A Quick Access menu of checkable `rows` under the button `id`.
    fn qat_menu(
        &self,
        id: &str,
        rows: Vec<(String, bool, Option<Message>)>,
        win: (f32, f32),
    ) -> Element<'_, Message> {
        use crate::ui::dropdown_list::{DropdownList, DropdownRow};
        let width = fit_width(rows.iter().map(|(label, _, _)| label.as_str()));
        let mut initial_selected: Option<usize> = None;
        let items: Vec<DropdownRow<'_, Message>> = rows
            .into_iter()
            .enumerate()
            .map(|(idx, (label, checked, on_press))| {
                // A workspace list's separator: a line.
                if label.is_empty() && on_press.is_none() {
                    return DropdownRow::header(crate::ui::kit::menu::entry(
                        crate::ui::kit::menu::Item::Separator,
                    ));
                }
                let el: Element<'_, Message> =
                    check_row(label.clone(), checked, on_press.clone()).into();
                if let Some(msg) = on_press {
                    if checked && initial_selected.is_none() {
                        initial_selected = Some(idx);
                    }
                    DropdownRow::item(el, label, msg)
                } else {
                    DropdownRow::header(el)
                }
            })
            .collect();
        let list = DropdownList::new(items)
            .selected(initial_selected)
            .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        let panel = container(list)
            .style(crate::ui::kit::menu::frame_style)
            .padding(icons::hairline())
            .width(Length::Fixed(width));
        self.place_dropdown(id, panel.into(), width, win.0)
    }

    /// Apply a Quick Access message. Returns whether the toolbar changed and
    /// should be saved, and what to run.
    pub fn on_qat(&mut self, msg: QatMsg) -> QatOutcome {
        match msg {
            QatMsg::Pick { item, cmd } => {
                self.close_dropdown();
                self.layout.qat_faces.insert(item, cmd.to_string());
                QatOutcome {
                    save: true,
                    run: Some(Message::MenuCommand(cmd.to_string())),
                    ..QatOutcome::default()
                }
            }
            QatMsg::Toggle(item) => {
                self.layout.qat_toggle(item);
                QatOutcome {
                    save: true,
                    ..QatOutcome::default()
                }
            }
            QatMsg::SetPosition(position) => {
                self.close_dropdown();
                self.layout.qat_position = position;
                self.layout.qat_hidden = false;
                QatOutcome {
                    save: true,
                    ..QatOutcome::default()
                }
            }
            QatMsg::MoreCommands => {
                self.close_dropdown();
                QatOutcome {
                    customize: true,
                    ..QatOutcome::default()
                }
            }
        }
    }
}

/// A Quick Access message.
#[derive(Clone, Debug)]
pub enum QatMsg {
    /// From the list of the split item `item`: run `cmd`, which its face
    /// shows from now on.
    Pick { item: String, cmd: &'static str },
    /// Add the item to the end of the toolbar, or take it off.
    Toggle(QatItem),
    /// Show the toolbar here while the ribbon is open.
    SetPosition(super::QatPosition),
    /// More Commands: the toolbar's page of Customize.
    MoreCommands,
}

/// What the app does after a Quick Access message.
#[derive(Default)]
pub struct QatOutcome {
    /// The toolbar changed and should be saved.
    pub save: bool,
    /// A message to run.
    pub run: Option<Message>,
    /// Open Customize on the toolbar's page.
    pub customize: bool,
}

/// The commands the customize menu offers, with their labels.
fn standard_items() -> Vec<(String, QatItem)> {
    let command = |cmd: &str| QatItem::Command(cmd.to_string());
    vec![
        (crate::tr!("ribbon-menu", "qat-new"), command("QNEW")),
        (crate::tr!("ribbon-menu", "qat-open"), command("OPEN")),
        (crate::tr!("ribbon-menu", "qat-save"), command("SAVE")),
        (crate::tr!("ribbon-menu", "qat-save-as"), command("SAVEAS")),
        // The toolbar's Print button is what plots.
        (crate::tr!("ribbon-menu", "qat-plot"), command("PRINT")),
        (
            crate::tr!("ribbon-menu", "qat-undo"),
            QatItem::Builtin(QatBuiltin::Undo),
        ),
        (
            crate::tr!("ribbon-menu", "qat-redo"),
            QatItem::Builtin(QatBuiltin::Redo),
        ),
        // Closes the active drawing (#4419); off until ticked.
        (crate::t!("Close").into_owned(), command("CLOSE")),
        (
            crate::tr!("ribbon-menu", "qat-measure"),
            command("MEASURE_MENU"),
        ),
        (
            crate::tr!("ribbon-menu", "switch-windows"),
            QatItem::Builtin(QatBuiltin::SwitchWindows),
        ),
        (
            crate::tr!("ribbon-menu", "user-interface"),
            QatItem::Builtin(QatBuiltin::UserInterface),
        ),
        (
            crate::tr!("ribbon-menu", "qat-batch-plot"),
            command("PUBLISH"),
        ),
        (
            crate::t!("Layer").into_owned(),
            QatItem::Builtin(QatBuiltin::LayerCombo),
        ),
        (
            crate::tr!("ribbon-menu", "qat-match-properties"),
            command("MATCHPROP"),
        ),
        (
            crate::tr!("ribbon-menu", "qat-plot-preview"),
            command("PREVIEW"),
        ),
        (
            crate::tr!("ribbon-menu", "qat-properties"),
            command("PROPERTIES"),
        ),
        (
            crate::t!("Sheet Set Manager").into_owned(),
            command("SHEETSET"),
        ),
    ]
}

/// A menu's title: semibold, with a line under it.
fn menu_header<'a>(title: String) -> Element<'a, Message> {
    let line =
        container(Space::new().width(Fill).height(icons::hairline())).style(|theme: &Theme| {
            container::Style {
                background: Some(Background::Color(chrome::border(theme))),
                ..Default::default()
            }
        });
    iced::widget::column![
        container(
            text(title)
                .size(metrics::QAT_MENU_TITLE_SIZE)
                .font(iced::Font::DEFAULT.weight(iced::font::Weight::Semibold))
                .style(|theme: &Theme| text::Style {
                    color: Some(chrome::strong(theme)),
                }),
        )
        .padding(metrics::QAT_MENU_TITLE_PAD),
        line,
    ]
    .width(Fill)
    .into()
}

/// A 1 px line across a menu.
fn menu_separator<'a>() -> Element<'a, Message> {
    container(
        container(Space::new().width(Fill).height(icons::hairline())).style(|theme: &Theme| {
            container::Style {
                background: Some(Background::Color(chrome::border(theme))),
                ..Default::default()
            }
        }),
    )
    .padding(metrics::QAT_MENU_SEP_PAD)
    .into()
}

/// Where Show Below / Above the Ribbon puts the toolbar: from below the
/// ribbon back to the title bar, from anywhere else below the ribbon.
pub(super) fn place_after(below: bool) -> super::QatPosition {
    if below {
        super::QatPosition::TitleBar
    } else {
        super::QatPosition::BelowRibbon
    }
}

/// Show Below / Above the Ribbon: disabled while the ribbon is closed.
fn place_row<'a>(label: String, below: bool, ribbon_closed: bool) -> Element<'a, Message> {
    let row = check_row(
        label,
        false,
        (!ribbon_closed).then_some(Message::RibbonQat(QatMsg::SetPosition(place_after(below)))),
    );
    if ribbon_closed {
        crate::ui::kit::tooltip(
            row,
            crate::tr!("ribbon-menu", "qat-place-unavailable"),
            TipPos::Right,
        )
    } else {
        row.into()
    }
}

/// The dropdown id of the list of the split item `id`.
fn split_dropdown_id(id: &str) -> String {
    format!("{SPLIT_PREFIX}{id}")
}

/// A command's tooltip: its label and the command it runs.
pub(super) fn command_tip(label: &str, cmd: &str) -> String {
    super::widgets::tool_tip_text(label, cmd)
}

/// `btn` with its tooltip, which it leaves out while its menu is `open`:
/// the tip would cover the menu's title.
fn tipped<'a>(
    btn: impl Into<Element<'a, Message>>,
    tip: String,
    open: bool,
) -> Element<'a, Message> {
    if open {
        return btn.into();
    }
    crate::ui::kit::tooltip_gap(
        btn,
        tip,
        TipPos::Bottom,
        crate::ui::style::ribbon_metrics::TIP_GAP,
    )
}

/// A 1 px line between two items.
fn separator<'a>() -> Element<'a, Message> {
    container(
        container(
            Space::new()
                .width(icons::hairline())
                .height(metrics::QAT_SEPARATOR_H),
        )
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::border(theme))),
            ..Default::default()
        }),
    )
    .padding([0.0, metrics::QAT_SEPARATOR_MARGIN])
    .into()
}

/// The icon of a command item, greyed out unless `enabled`; a command with
/// no icon shows its name.
pub(super) fn face_icon<'a>(face: &Face, size: f32, enabled: bool) -> Element<'a, Message> {
    match face.icon {
        FaceIcon::Chrome(bytes) if enabled => icons::chrome(bytes, size),
        FaceIcon::Chrome(bytes) => icons::chrome_disabled(bytes, size),
        FaceIcon::Tool(IconKind::Svg(bytes)) if enabled => icons::tool(bytes, size),
        FaceIcon::Tool(IconKind::Svg(bytes)) => icons::tool_disabled(bytes, size),
        FaceIcon::Tool(IconKind::Glyph(glyph)) => text(glyph).size(size * 0.7).into(),
        FaceIcon::Text => row![text(face.label.clone())
            .size(metrics::QAT_TEXT_SIZE)
            .wrapping(iced::widget::text::Wrapping::None)
            .style(move |theme: &Theme| text::Style {
                color: (!enabled).then(|| chrome::muted(theme)),
            })]
        .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ribbon_list_has_its_toolbar_copy() {
        for control in LISTS.iter().map(|list| list.control) {
            let (id, source) = list_ids(control).expect("a list");
            assert_eq!(list_source(id), Some(source));
            assert_eq!(list_control(source), Some(control));
            assert!(!list_name(control).is_empty());
        }
        assert!(list_ids(QatBuiltin::Undo).is_none());
        assert!(list_source(QAT_SWITCH_ID).is_none());
    }

    #[test]
    fn a_toolbar_list_opens_its_ribbon_list_from_any_tab() {
        let mut ribbon = Ribbon::default();
        // The Annotate styles open from the Draw tab too.
        ribbon.select(0);
        for control in LISTS.iter().map(|list| list.control) {
            ribbon.layout.qat_add(QatItem::Builtin(control));
            let (id, _) = list_ids(control).unwrap();
            ribbon.toggle_dropdown(id);
            let opens = ribbon
                .dropdown_overlay(&[], &[], (1400.0, 900.0), false, &[], &[], 0, &[])
                .is_some();
            assert!(opens, "{id}");
            ribbon.close_dropdown();
        }
    }

    #[test]
    fn a_toolbar_list_opens_with_its_panel_hidden() {
        let mut ribbon = Ribbon::default();
        ribbon
            .layout
            .hidden_panels
            .insert("annotate/Dimensions".into());
        ribbon
            .layout
            .qat_add(QatItem::Builtin(QatBuiltin::DimStyle));
        ribbon.toggle_dropdown("QAT_DIM_STYLE");
        assert!(ribbon
            .dropdown_overlay(&[], &[], (1400.0, 900.0), false, &[], &[], 0, &[])
            .is_some());
    }

    #[test]
    fn a_right_clicked_ribbon_list_goes_on_the_toolbar() {
        use super::super::ribbon_menu::RibbonMenuMsg;
        let mut ribbon = Ribbon::default();
        let color = QatItem::Builtin(QatBuiltin::Color);
        assert_eq!(list_control(PROP_COLOR_ID), Some(QatBuiltin::Color));
        assert!(ribbon.on_menu(RibbonMenuMsg::QatToggle(color.clone())));
        assert!(ribbon.layout.qat_has(&color));
        assert!(ribbon.on_menu(RibbonMenuMsg::QatToggle(color.clone())));
        assert!(!ribbon.layout.qat_has(&color));
    }

    #[test]
    fn the_default_toolbar_keeps_its_icons_and_labels() {
        let ribbon = Ribbon::default();
        let new = ribbon.command_face("QNEW");
        assert_eq!(new.label, "New");
        assert!(matches!(new.icon, FaceIcon::Chrome(icon) if icon == icons::DOC_NEW));
        assert_eq!(ribbon.command_face("PRINT").label, "Print");
    }

    #[test]
    fn a_ribbon_command_takes_the_ribbon_buttons_face() {
        let ribbon = Ribbon::default();
        let face = ribbon.command_face("HATCH");
        assert!(matches!(face.icon, FaceIcon::Tool(_)));
        assert!(!face.label.is_empty());
        // A slide-out tool and a dropdown item are found too.
        assert_eq!(ribbon.command_face("SPLINE").label, "Spline Fit");
        assert_eq!(ribbon.command_face("AREA").label, "Area");
        // A dropdown by its id shows the dropdown.
        assert_eq!(
            ribbon.command_face("MEASURE_MENU").label,
            crate::t!("Measure")
        );
    }

    #[test]
    fn a_menu_command_takes_the_menu_entry_and_an_unknown_one_its_name() {
        let ribbon = Ribbon::default();
        // The menu entry has no name of its own: its command's.
        assert_eq!(ribbon.command_face("ZOOM E").label, "Zoom Extents");
        let unknown = ribbon.command_face("NOSUCHCOMMAND");
        assert_eq!(unknown.label, "NOSUCHCOMMAND");
        assert!(matches!(unknown.icon, FaceIcon::Text));
    }

    #[test]
    fn a_split_item_runs_the_variant_last_chosen() {
        let mut ribbon = Ribbon::default();
        ribbon.layout.qat = vec![QatItem::Command("MEASURE_MENU".into())];
        let (id, _, items, default) = ribbon.ribbon_dropdown("measure_menu").unwrap();
        assert_eq!(id, "MEASURE_MENU");
        assert_eq!(ribbon.qat_face_command(id, items, default), "DIST");

        let out = ribbon.on_qat(QatMsg::Pick {
            item: id.to_string(),
            cmd: "AREA",
        });
        assert!(out.save);
        assert!(matches!(out.run, Some(Message::MenuCommand(ref cmd)) if cmd == "AREA"));
        let (id, _, items, default) = ribbon.ribbon_dropdown(id).unwrap();
        assert_eq!(ribbon.qat_face_command(id, items, default), "AREA");

        // A saved face the list no longer has falls back to the default.
        ribbon
            .layout
            .qat_faces
            .insert("MEASURE_MENU".to_string(), "GONE".to_string());
        let (id, _, items, default) = ribbon.ribbon_dropdown("MEASURE_MENU").unwrap();
        assert_eq!(ribbon.qat_face_command(id, items, default), "DIST");
    }

    #[test]
    fn a_plain_command_is_not_a_split_item() {
        let ribbon = Ribbon::default();
        assert!(ribbon.ribbon_dropdown("LINE").is_none());
        // Hatch has variants on the ribbon, so it is one.
        assert!(ribbon.ribbon_dropdown("HATCH").is_some());
        assert!(ribbon.ribbon_dropdown("ZOOM E").is_none());
    }

    #[test]
    fn no_quick_access_menu_opens_without_a_drawing() {
        for id in [
            QAT_SWITCH_ID,
            QAT_UI_ID,
            QAT_CUSTOMIZE_ID,
            QAT_LAYER_COMBO_ID,
            &split_dropdown_id("MEASURE_MENU"),
        ] {
            assert!(!super::super::works_without_drawing(id), "{id}");
        }
        let ribbon = Ribbon::default();
        assert!(ribbon
            .qat_overlay(QAT_SWITCH_ID, (800.0, 600.0), true, &[])
            .is_none());
    }

    #[test]
    fn the_customize_menu_ticks_and_toggles_its_commands() {
        let mut ribbon = Ribbon::default();
        let standard = standard_items();
        // The default toolbar ticks New to Redo, Plot being its Print.
        let ticked: Vec<bool> = standard
            .iter()
            .map(|(_, item)| ribbon.layout.qat_has(item))
            .collect();
        assert_eq!(&ticked[..7], [true; 7]);
        assert!(ticked[7..].iter().all(|on| !on));

        let layer = QatItem::Builtin(QatBuiltin::LayerCombo);
        assert!(ribbon.on_qat(QatMsg::Toggle(layer.clone())).save);
        assert_eq!(ribbon.layout.qat.last(), Some(&layer));
        ribbon.on_qat(QatMsg::Toggle(layer.clone()));
        assert!(!ribbon.layout.qat_has(&layer));
    }

    #[test]
    fn a_command_items_look_is_worked_out_once_and_forgotten_with_the_tabs() {
        let mut ribbon = Ribbon::default();
        assert!(matches!(
            ribbon.qat_look("measure_menu"),
            QatLook::Split {
                id: "MEASURE_MENU",
                ..
            }
        ));
        assert!(matches!(
            ribbon.qat_look("LINE"),
            QatLook::Plain { runs: true, .. }
        ));
        assert_eq!(ribbon.qat_cache.borrow().looks.len(), 2);
        // The same command in other case is the same entry.
        ribbon.qat_look("line");
        assert_eq!(ribbon.qat_cache.borrow().looks.len(), 2);
        ribbon.set_modules(Vec::new());
        assert!(ribbon.qat_cache.borrow().looks.is_empty());
    }

    #[test]
    fn the_customize_list_has_layer_and_sheet_sets_and_no_zoom_extents() {
        let items = standard_items();
        let commands: Vec<String> = items
            .iter()
            .filter_map(|(_, item)| match item {
                QatItem::Command(cmd) => Some(cmd.clone()),
                _ => None,
            })
            .collect();
        assert!(!commands.iter().any(|cmd| cmd.starts_with("ZOOM")));
        // Sheet Set Manager comes right after Properties, last.
        assert_eq!(&commands[commands.len() - 2..], ["PROPERTIES", "SHEETSET"]);
        let layer = items
            .iter()
            .find(|(_, item)| *item == QatItem::Builtin(QatBuiltin::LayerCombo))
            .unwrap();
        assert_eq!(layer.0, crate::t!("Layer"));
    }

    #[test]
    fn batch_plot_and_plot_preview_have_icons() {
        let ribbon = Ribbon::default();
        let publish = ribbon.command_face("PUBLISH");
        assert!(matches!(publish.icon, FaceIcon::Tool(IconKind::Svg(_))));
        assert_eq!(publish.label, crate::tr!("ribbon-menu", "qat-batch-plot"));
        assert!(matches!(
            ribbon.command_face("PREVIEW").icon,
            FaceIcon::Chrome(_)
        ));
    }

    #[test]
    fn a_command_ocs_lacks_is_greyed_out_and_has_no_key_tip() {
        let mut ribbon = Ribbon::default();
        let missing = QatItem::Command("NOSUCHCOMMAND".into());
        assert!(!ribbon.item_runs(&missing));
        assert!(ribbon.item_runs(&QatItem::Command("LINE".into())));
        assert!(ribbon.item_runs(&QatItem::Command("MEASURE_MENU".into())));
        assert!(ribbon.item_runs(&QatItem::Builtin(QatBuiltin::UserInterface)));
        assert!(matches!(
            ribbon.qat_look("NOSUCHCOMMAND"),
            QatLook::Plain { runs: false, .. }
        ));

        // A ribbon button's command runs although it is not registered.
        assert!(!crate::ui::runnable::runs("_SSMTOGGLE"));
        assert!(ribbon.item_runs(&QatItem::Command("_SSMTOGGLE".into())));
        // Nor a LISP file's command, until the file is loaded.
        let mine = QatItem::Command("QATLISP".into());
        assert!(!ribbon.item_runs(&mine));
        crate::ui::runnable::register("QATLISP");
        assert!(ribbon.item_runs(&mine));
        crate::ui::runnable::unregister("QATLISP");
        assert!(!ribbon.item_runs(&mine));

        // The customize menu cannot add it, but can take it off again.
        assert!(!ribbon.can_toggle(&missing));
        ribbon.layout.qat = vec![QatItem::Command("LINE".into()), missing.clone()];
        assert!(ribbon.can_toggle(&missing));
        let tips = ribbon.qat_tips();
        assert_eq!(tips.len(), 1);
        assert_eq!(tips[0].target, "LINE");
    }

    /// #6051: a layer list set wider has that width where there is room, gives
    /// it up before a button goes behind the overflow, and is never narrower
    /// than it was.
    #[test]
    fn a_wide_layer_list_gives_way_before_the_buttons_do() {
        let mut ribbon = Ribbon::new();
        ribbon.layout.qat = vec![
            QatItem::Builtin(QatBuiltin::LayerCombo),
            QatItem::Command("SAVE".into()),
            QatItem::Command("PLOT".into()),
        ];
        let width = |ribbon: &Ribbon| ribbon.qat_list_w(0, metrics::QAT_COMBO_W);
        let set = |ribbon: &mut Ribbon, w| {
            ribbon.set_qat_widths(vec![(QatBuiltin::LayerCombo, Some(w))]);
        };
        ribbon.set_window_size((1920.0, 1000.0));
        assert_eq!(ribbon.title_qat_fit().0, Some(3));
        assert_eq!(width(&ribbon), metrics::QAT_COMBO_W);
        set(&mut ribbon, 400);
        assert_eq!(ribbon.title_qat_fit().0, Some(3));
        assert_eq!(width(&ribbon), 400.0);
        // Narrower windows: first the list, then the buttons.
        let mut widths = Vec::new();
        for win in (100..1920).rev().step_by(20) {
            ribbon.set_window_size((win as f32, 1000.0));
            let (shown, _) = ribbon.title_qat_fit();
            let list = width(&ribbon);
            assert!((metrics::QAT_COMBO_W..=400.0).contains(&list));
            assert!(shown == Some(3) || list == metrics::QAT_COMBO_W, "{win}: {shown:?} {list}");
            widths.push(list);
        }
        assert!(widths.iter().any(|w| *w > metrics::QAT_COMBO_W && *w < 400.0));
        set(&mut ribbon, 5000);
        ribbon.set_window_size((3840.0, 1000.0));
        ribbon.title_qat_fit();
        assert_eq!(width(&ribbon), 600.0);
    }
}
