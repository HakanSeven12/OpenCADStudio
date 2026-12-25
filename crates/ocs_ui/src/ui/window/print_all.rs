use crate::ui::message::Message;
use crate::t;
use crate::ui::style::common::muted_style as muted;
use iced::widget::{
    Space, button, checkbox, column, container, pick_list, row, scrollable, text,
};
use iced::{Background, Border, Element, Length, Theme};

/// Width of the page setup picker of a row and of the one for the selected rows.
const SETUP_PICKER_WIDTH: f32 = 190.0;

/// The page setup a sheet of Print All plots with: the layout's own, or one
/// of the drawing's named page setups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupChoice {
    /// The page setup stored in the layout itself.
    Own,
    /// A named page setup of the drawing (`ACAD_PLOTSETTINGS`).
    Named(String),
}

impl std::fmt::Display for SetupChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SetupChoice::Own => f.write_str(&t!("<Layout's own>")),
            SetupChoice::Named(name) => f.write_str(name),
        }
    }
}

pub fn view_window<'a>(
    state: &'a PrintAll,
    printer: Option<&'a str>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let layouts = &state.print_all_layouts;
    let selected = layouts.iter().filter(|(_, checked)| *checked).count();
    let has_named = !state.print_all_setup_names.is_empty();
    let choices: Vec<SetupChoice> = std::iter::once(SetupChoice::Own)
        .chain(
            state
                .print_all_setup_names
                .iter()
                .cloned()
                .map(SetupChoice::Named),
        )
        .collect();
    let rows: Vec<Element<'a, Message>> = layouts
        .iter()
        .map(|(name, checked)| {
            let layout = name.clone();
            let choice = state.setup_choice(name);
            let paper = state.sheet_label(name).unwrap_or_default();
            let mut line = row![
                checkbox(*checked)
                    .label(name.clone())
                    .on_toggle(move |_| Message::Print(PrintMsg::AllToggle(layout.clone())))
                    .size(16)
                    .text_size(12),
                Space::new().width(Length::Fill),
                text(paper).size(11).style(muted),
            ]
            .spacing(10)
            .align_y(iced::Center);
            if has_named {
                let layout = name.clone();
                line = line.push(
                    pick_list(Some(choice), choices.clone(), |c| c.to_string())
                        .on_select(move |c| {
                            Message::Print(PrintMsg::AllSetup(layout.clone(), c))
                        })
                        .text_size(11)
                        .padding([2, 6])
                        .width(SETUP_PICKER_WIDTH),
                );
            }
            container(line)
                .padding([4, 8])
                .width(Length::Fill)
                .into()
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

    // The page setup of every selected layout at once, and whether the
    // choices are written into the layouts when the sheets are output.
    let setup_row: Element<'a, Message> = if has_named {
        let mut bulk = pick_list(None::<SetupChoice>, choices, |c| c.to_string())
            .placeholder(t!("Page setup for the selected layouts").into_owned())
            .text_size(11)
            .padding([3, 6])
            .width(SETUP_PICKER_WIDTH + 70.0);
        if selected > 0 {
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
        .into()
    } else {
        text(t!(
            "No named page setups in this drawing. Create them with New in PAGESETUP, or bring them in with PSETUPIN."
        ))
        .size(11)
        .style(muted)
        .into()
    };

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
    /// Plot one layout with its own page setup or a named one.
    AllSetup(String, SetupChoice),
    /// Plot every selected layout with its own page setup or a named one.
    AllSetupSelected(SetupChoice),
    /// Write the chosen named page setups into their layouts on output.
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
    /// The named page setup each layout plots with, by layout name. A layout
    /// that is not here plots with its own page setup.
    pub print_all_setups: std::collections::HashMap<String, String>,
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
            .map_or(SetupChoice::Own, |name| SetupChoice::Named(name.clone()))
    }

    /// What `layout` prints on with the page setup chosen for it.
    pub fn sheet_label(&self, layout: &str) -> Option<String> {
        match self.print_all_setups.get(layout) {
            Some(setup) => self.print_all_setup_sheets.get(setup).cloned(),
            None => self.print_all_layout_sheets.get(layout).cloned(),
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
            SetupChoice::Named(name) => {
                self.print_all_setups.insert(layout.to_string(), name);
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
