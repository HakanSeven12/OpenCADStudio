use crate::ui::message::Message;
use crate::t;
use crate::ui::style::common::muted_style as muted;
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text};
use iced::{Background, Border, Element, Length, Theme};

pub fn view_window<'a>(
    layouts: &'a [(String, bool)],
    printer: Option<&'a str>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let selected = layouts.iter().filter(|(_, checked)| *checked).count();
    let rows: Vec<Element<'a, Message>> = layouts
        .iter()
        .map(|(name, checked)| {
            let layout = name.clone();
            container(
                checkbox(*checked)
                    .label(name.clone())
                    .on_toggle(move |_| Message::Print(PrintMsg::AllToggle(layout.clone())))
                    .size(16)
                    .text_size(12),
            )
            .padding([6, 8])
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
        print = print.on_press(Message::Print(PrintMsg::AllPrint));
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
                Space::new().width(Length::Fill),
                text(summary).size(11).style(muted),
            ]
            .spacing(6)
            .align_y(iced::Center),
            list_panel,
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
}

impl PrintAll {
    /// Applies a message that only ticks layouts. Hands back the rest.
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
            other => return Some(other),
        }
        None
    }
}
