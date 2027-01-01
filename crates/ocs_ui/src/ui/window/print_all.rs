use crate::ui::message::Message;
use crate::t;
use crate::ui::style::common::muted_style as muted;
use crate::io::paper_catalog::{self, Orientation, PaperSize};
use iced::widget::{
    Row, Space, button, checkbox, column, container, pick_list, row, scrollable, text,
};
use iced::{Background, Border, Element, Length, Theme};

/// Width of the page setup picker of a row and of the one for the selected rows.
const SETUP_PICKER_WIDTH: f32 = 215.0;

/// Width of the orientation picker of a row.
const ORIENTATION_PICKER_WIDTH: f32 = 95.0;

/// The page setup a sheet of Print All plots with: the layout's own, or one
/// of the drawing's named page setups, or its own on another paper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupChoice {
    /// The page setup stored in the layout itself.
    Own,
    /// A named page setup of the drawing (`ACAD_PLOTSETTINGS`).
    Named(String),
    /// The layout's own page setup on this paper (its canonical media name),
    /// the sheet reduced or enlarged to it.
    Paper(String),
}

impl std::fmt::Display for SetupChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SetupChoice::Own => f.write_str(&t!("<Layout's own>")),
            SetupChoice::Named(name) => f.write_str(name),
            SetupChoice::Paper(name) => match paper_catalog::resolve(name) {
                Some(paper) => f.write_str(&paper.display()),
                None => f.write_str(name),
            },
        }
    }
}

/// The sheet a layout's own page setup prints on.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnSheet {
    /// Canonical media name of the paper.
    pub paper: String,
    /// Width and height as plotted, in millimetres.
    pub size_mm: (f64, f64),
    /// The plot is scaled to fit whatever the paper is.
    pub fit: bool,
}

impl OwnSheet {
    pub fn landscape(&self) -> bool {
        self.size_mm.0 > self.size_mm.1
    }
}

/// `ISO A1 (594 × 841 mm) · Landscape`.
pub fn sheet_text(paper: &PaperSize, landscape: bool) -> String {
    format!("{} · {}", paper.display(), orientation_text(landscape))
}

fn orientation_text(landscape: bool) -> String {
    if landscape { t!("Landscape") } else { t!("Portrait") }.into_owned()
}

/// Width and height of a paper as plotted, in millimetres.
pub fn paper_mm(paper: &PaperSize, landscape: bool) -> (f64, f64) {
    paper.sheet_mm(if landscape {
        Orientation::Landscape
    } else {
        Orientation::Portrait
    })
}

/// Scale that takes a sheet to another paper whole. Series papers halve only
/// to the millimetre (841 mm to 420 mm), so a scale that close to a power of
/// two is that power: an A1 sheet prints on A3 at 1:2, not at 1:2.0024.
pub fn sheet_ratio(from: (f64, f64), to: (f64, f64)) -> f64 {
    let ratio = (to.0 / from.0.max(1e-9)).min(to.1 / from.1.max(1e-9));
    if !ratio.is_finite() || ratio <= 0.0 {
        return 1.0;
    }
    let power = 2f64.powi(ratio.log2().round() as i32);
    if (ratio / power - 1.0).abs() < 0.004 { power } else { ratio }
}

pub fn view_window<'a>(
    state: &'a PrintAll,
    printer: Option<&'a str>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let layouts = &state.print_all_layouts;
    let selected = layouts.iter().filter(|(_, checked)| *checked).count();
    let rows: Vec<Element<'a, Message>> = layouts
        .iter()
        .map(|(name, checked)| {
            layout_row(state, name, *checked)
        })
        .collect();
    let list: Element<'a, Message> = if rows.is_empty() {
        container(
            text(t!("No paper layouts are available."))
                .size(12)
                .style(muted),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    } else {
        scrollable(column(rows).spacing(2))
            .height(sizing.height)
            .into()
    };
    let printer = printer
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| t!("Default printer").into_owned());
    let summary = if selected == 1 {
        t!("1 layout selected").into_owned()
    } else {
        format!("{selected} {}", t!("layouts selected"))
    };

    let mut pdf = button(text(t!("PDF")).size(11))
        .style(button::secondary)
        .padding([5, 16]);
    let mut print = button(text(t!("Print")).size(11))
        .style(button::primary)
        .padding([5, 18]);
    if selected > 0 {
        pdf = pdf.on_press(Message::Print(PrintMsg::AllPdf));
        print = print.on_press(crate::ui::style::form::on_enter(Message::Print(
            PrintMsg::AllPrint,
        )));
    }

    let list_panel = container(list)
        .width(sizing.width)
        .height(sizing.height)
        .padding(4)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.weak.color)),
            border: Border {
                color: theme.palette().background.neutral.color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });

    let setup_row = bulk_setup_row(state, selected > 0);

    container(
        column![
            text(t!(
                "Select the layouts to output. Each page is printed in Layout mode."
            ))
            .size(12),
            row![
                button(text(t!("Select all")).size(11))
                    .on_press(Message::Print(PrintMsg::AllSelectAll))
                    .style(button::secondary)
                    .padding([4, 10]),
                button(text(t!("Select none")).size(11))
                    .on_press(Message::Print(PrintMsg::AllSelectNone))
                    .style(button::secondary)
                    .padding([4, 10]),
                pick_list(None::<String>, state.sheet_labels(), |s: &String| s.clone())
                    .placeholder(t!("Select by paper").into_owned())
                    .on_select(|paper| Message::Print(PrintMsg::AllSelectPaper(paper)))
                    .text_size(11)
                    .padding([3, 6])
                    .width(220),
                Space::new().width(Length::Fill),
                text(summary).size(11).style(muted),
            ]
            .spacing(6)
            .align_y(iced::Center),
            list_panel,
            setup_row,
            row![
                text(format!("{}: {printer}", t!("Printer")))
                    .size(11)
                    .style(muted),
                Space::new().width(Length::Fill),
                button(text(t!("Options…")).size(11))
                    .on_press(Message::Print(PrintMsg::AllOptions))
                    .style(button::secondary)
                    .padding([5, 12]),
                pdf,
                print,
            ]
            .spacing(7)
            .align_y(iced::Center),
        ]
        .spacing(10),
    )
    .padding(14)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

/// A layout's line: its tick, the sheet it prints on, and the page setup and
/// orientation it prints with.
fn layout_row<'a>(state: &'a PrintAll, name: &'a str, checked: bool) -> Element<'a, Message> {
    let choices: &'a [SetupChoice] = &state.print_all_choices;
    let layout = name.to_owned();
    let choice = state.setup_choice(name);
    let paper = state.sheet_label(name).unwrap_or_default();
    let scale = state
        .page_ratio(name)
        .filter(|ratio| (ratio - 1.0).abs() > 1e-9)
        .map(|ratio| format!(" · {}", ratio_text(ratio)))
        .unwrap_or_default();
    let picked = name.to_owned();
    let mut line = row![
        checkbox(checked)
            .label(name.to_owned())
            .on_toggle(move |_| Message::Print(PrintMsg::AllToggle(layout.clone())))
            .size(16)
            .text_size(12),
        Space::new().width(Length::Fill),
        text(format!("{paper}{scale}")).size(11).style(muted),
        pick_list(Some(choice.clone()), choices, |c| c.to_string())
            .on_select(move |c| Message::Print(PrintMsg::AllSetup(picked.clone(), c)))
            .text_size(11)
            .padding([2, 6])
            .width(SETUP_PICKER_WIDTH),
    ]
    .spacing(10)
    .align_y(iced::Center);
    // A named page setup brings its own orientation.
    line = if matches!(choice, SetupChoice::Named(_)) {
        line.push(Space::new().width(ORIENTATION_PICKER_WIDTH))
    } else {
        let layout = name.to_owned();
        line.push(
            pick_list(Some(state.landscape(name)), &[false, true][..], |on| {
                orientation_text(*on)
            })
            .on_select(move |on| Message::Print(PrintMsg::AllOrientation(layout.clone(), on)))
            .text_size(11)
            .padding([2, 6])
            .width(ORIENTATION_PICKER_WIDTH),
        )
    };
    container(line)
        .padding([4, 8])
        .width(Length::Fill)
        .into()
}

/// The page setup of every selected layout at once, and whether the
/// choices are written into the layouts when the sheets are output.
fn bulk_setup_row<'a>(state: &'a PrintAll, any_selected: bool) -> Row<'a, Message> {
    let choices: &'a [SetupChoice] = &state.print_all_choices;
    let mut bulk = pick_list(None::<SetupChoice>, choices, |c| c.to_string())
        .placeholder(t!("Page setup for the selected layouts").into_owned())
        .text_size(11)
        .padding([3, 6])
        .width(SETUP_PICKER_WIDTH + 70.0);
    if any_selected {
        bulk = bulk.on_select(|c| Message::Print(PrintMsg::AllSetupSelected(c)));
    }
    row![
        bulk,
        Space::new().width(Length::Fill),
        checkbox(state.print_all_save_to_layouts)
            .label(t!("Save the page setups to the layouts"))
            .on_toggle(|on| Message::Print(PrintMsg::AllSaveToLayouts(on)))
            .size(15)
            .text_size(11),
    ]
    .spacing(8)
    .align_y(iced::Center)
}

/// `1:2`, `1.4142:1`.
fn ratio_text(ratio: f64) -> String {
    let short = |value: f64| {
        let text = format!("{value:.4}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    if ratio >= 1.0 {
        format!("{}:1", short(ratio))
    } else {
        format!("1:{}", short(1.0 / ratio))
    }
}

/// Printing to a printer and the Print All dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PrintMsg {
    /// Send current layout to the system printer (via lp / lpr).
    ToPrinter,
    /// Callback from the async printer job.
    /// Web never constructs it — printing opens the PDF preview instead.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Result(Result<String, String>),
    /// Open the paper-layout batch output dialog.
    AllOpen,
    /// Toggle one paper layout in the batch.
    AllToggle(String),
    /// Select or clear every paper layout in the batch.
    AllSelectAll,
    AllSelectNone,
    /// Select exactly the layouts whose sheet is the given one (its label).
    AllSelectPaper(String),
    /// Plot one layout with its own page setup, a named one or on a paper.
    AllSetup(String, SetupChoice),
    /// Turn the sheet of one layout: landscape when true.
    AllOrientation(String, bool),
    /// The same choice for every selected layout.
    AllSetupSelected(SetupChoice),
    /// Write the chosen page setups into their layouts on output.
    AllSaveToLayouts(bool),
    /// Edit the shared batch output settings in the Plot dialog.
    AllOptions,
    /// Save the selected layouts as one multi-page PDF.
    AllPdf,
    /// Save the selected layouts as one multi-page PDF at a given path
    /// (automation: no file picker).
    AllPdfTo(std::path::PathBuf),
    /// Callback after the multi-page PDF path is picked or cancelled.
    AllPdfPath(Option<std::path::PathBuf>),
    /// Send the selected layouts to the configured printer as one job.
    AllPrint,
    /// Completion of a Print All PDF or printer job.
    AllFinished(Result<String, String>),
}

/// Printing every layout: the options chosen and the settings they replaced.
#[derive(Default)]
pub struct PrintAll {
    /// Paper layouts shown by Print All, in tab order with their selection.
    pub print_all_layouts: Vec<(String, bool)>,
    /// True while the Plot dialog is editing settings for Print All.
    pub print_all_options: bool,
    /// True when Print All should override each layout's page setup.
    pub print_all_settings_override: bool,
    /// Settings restored when the Print All options dialog is cancelled.
    pub print_all_options_prev: Option<crate::ui::window::plot::PlotDialogState>,
    /// Plot style restored together with cancelled Print All options.
    pub print_all_plot_style_prev: Option<Option<crate::io::plot_style::PlotStyleTable>>,
    /// Plot window restored together with cancelled Print All options.
    pub print_all_plot_window_prev: Option<Option<(f64, f64, f64, f64)>>,
    pub print_all_plot_setup_prev: Option<Option<document::objects::PlotSettings>>,
    /// The named page setup or the paper each layout plots with, by layout
    /// name. A layout that is not here plots with its own page setup.
    pub print_all_setups: std::collections::HashMap<String, SetupChoice>,
    /// Layouts whose sheet is turned from their own page setup, landscape
    /// when true.
    pub print_all_landscape: std::collections::HashMap<String, bool>,
    /// What the pickers offer: the layout's own, the named setups, the papers.
    pub print_all_choices: Vec<SetupChoice>,
    /// The sheet each layout's own page setup prints on, by layout name.
    pub print_all_own_sheets: std::collections::HashMap<String, OwnSheet>,
    /// The drawing's named page setups, in dictionary order.
    pub print_all_setup_names: Vec<String>,
    /// What each layout's own page setup prints on (`ISO A1 · Landscape`), by
    /// layout name.
    pub print_all_layout_sheets: std::collections::HashMap<String, String>,
    /// The same for each named page setup, by its name.
    pub print_all_setup_sheets: std::collections::HashMap<String, String>,
    /// Write the chosen named page setups into their layouts on output, as
    /// Set Current does in the Plot dialog.
    pub print_all_save_to_layouts: bool,
}

impl PrintAll {
    /// The page setup `layout` plots with.
    pub fn setup_choice(&self, layout: &str) -> SetupChoice {
        self.print_all_setups
            .get(layout)
            .cloned()
            .unwrap_or(SetupChoice::Own)
    }

    /// Whether the sheet of `layout` lies landscape, by its own page setup or
    /// as turned here.
    pub fn landscape(&self, layout: &str) -> bool {
        self.print_all_landscape.get(layout).copied().unwrap_or_else(|| {
            self.print_all_own_sheets
                .get(layout)
                .is_some_and(OwnSheet::landscape)
        })
    }

    /// The paper and orientation `layout` plots on when they are not those of
    /// its own page setup or of a named one.
    pub fn page(&self, layout: &str) -> Option<(PaperSize, bool)> {
        let paper = match self.print_all_setups.get(layout) {
            Some(SetupChoice::Named(_)) => return None,
            Some(SetupChoice::Paper(paper)) => paper_catalog::resolve(paper)?,
            _ => {
                self.print_all_landscape.get(layout)?;
                let own = self.print_all_own_sheets.get(layout)?;
                paper_catalog::from_drawing(&own.paper, own.size_mm.0, own.size_mm.1)
            }
        };
        Some((paper, self.landscape(layout)))
    }

    /// The scale the sheet of `layout` is brought to the chosen paper with.
    pub fn page_ratio(&self, layout: &str) -> Option<f64> {
        let (paper, landscape) = self.page(layout)?;
        let own = self.print_all_own_sheets.get(layout)?;
        (!own.fit).then(|| sheet_ratio(own.size_mm, paper_mm(&paper, landscape)))
    }

    /// What `layout` prints on with the page setup chosen for it.
    pub fn sheet_label(&self, layout: &str) -> Option<String> {
        if let Some((paper, landscape)) = self.page(layout) {
            return Some(sheet_text(&paper, landscape));
        }
        match self.print_all_setups.get(layout) {
            Some(SetupChoice::Named(setup)) => self.print_all_setup_sheets.get(setup).cloned(),
            _ => self.print_all_layout_sheets.get(layout).cloned(),
        }
    }

    /// The sheets the listed layouts print on, each once, in list order.
    pub fn sheet_labels(&self) -> Vec<String> {
        let mut labels: Vec<String> = Vec::new();
        for (name, _) in &self.print_all_layouts {
            if let Some(label) = self.sheet_label(name) {
                if !labels.contains(&label) {
                    labels.push(label);
                }
            }
        }
        labels
    }

    fn set_setup(&mut self, layout: &str, choice: SetupChoice) {
        match choice {
            SetupChoice::Own => {
                self.print_all_setups.remove(layout);
            }
            choice => {
                self.print_all_setups.insert(layout.to_string(), choice);
            }
        }
        // Another paper keeps the orientation; the other two bring theirs.
        if !matches!(self.print_all_setups.get(layout), Some(SetupChoice::Paper(_))) {
            self.print_all_landscape.remove(layout);
        }
        self.settle_own(layout);
    }

    fn set_landscape(&mut self, layout: &str, landscape: bool) {
        let own = self.print_all_own_sheets.get(layout).map(OwnSheet::landscape);
        if own == Some(landscape) {
            self.print_all_landscape.remove(layout);
        } else {
            self.print_all_landscape.insert(layout.to_string(), landscape);
        }
        self.settle_own(layout);
    }

    /// The layout's own paper the way it lies is the layout's own page setup.
    fn settle_own(&mut self, layout: &str) {
        let own = self.print_all_own_sheets.get(layout).map(|own| &own.paper);
        if let Some(SetupChoice::Paper(paper)) = self.print_all_setups.get(layout) {
            if own == Some(paper) && !self.print_all_landscape.contains_key(layout) {
                self.print_all_setups.remove(layout);
            }
        }
    }

    /// Applies a message that only edits the dialog's choices. Hands back the rest.
    pub fn edit(&mut self, msg: PrintMsg) -> Option<PrintMsg> {
        match msg {
            PrintMsg::AllToggle(name) => {
                if let Some((_, on)) = self.print_all_layouts.iter_mut().find(|(n, _)| *n == name) {
                    *on = !*on;
                }
            }
            PrintMsg::AllSelectAll => self.print_all_layouts.iter_mut().for_each(|(_, on)| *on = true),
            PrintMsg::AllSelectNone => {
                self.print_all_layouts.iter_mut().for_each(|(_, on)| *on = false)
            }
            PrintMsg::AllSelectPaper(paper) => {
                let ticks: Vec<bool> = self
                    .print_all_layouts
                    .iter()
                    .map(|(name, _)| self.sheet_label(name).as_deref() == Some(paper.as_str()))
                    .collect();
                for ((_, on), tick) in self.print_all_layouts.iter_mut().zip(ticks) {
                    *on = tick;
                }
            }
            PrintMsg::AllSetup(layout, choice) => self.set_setup(&layout, choice),
            PrintMsg::AllOrientation(layout, landscape) => self.set_landscape(&layout, landscape),
            PrintMsg::AllSetupSelected(choice) => {
                let selected: Vec<String> = self
                    .print_all_layouts
                    .iter()
                    .filter(|(_, on)| *on)
                    .map(|(name, _)| name.clone())
                    .collect();
                for layout in selected {
                    self.set_setup(&layout, choice.clone());
                }
            }
            PrintMsg::AllSaveToLayouts(on) => self.print_all_save_to_layouts = on,
            other => return Some(other),
        }
        None
    }
}
