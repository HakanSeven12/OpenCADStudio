//! MultiPlot dialog — automatic Model Space drawing-frame detection and batch PDF output (#2326).

use ocs_commands::output::multiplot::format_short_dim as format_dim;
use std::fmt;

use iced::widget::{
    button, checkbox, column, container, mouse_area, row, scrollable, text, text_input, Space,
};
use iced::{Background, Border, Element, Length, Theme};
use ocs_commands::output::multiplot::{
    DetectedFrame, FrameDetectMode, FrameSortOrder, MultiPlotOrientation, MultiPlotOutputMode,
    TargetChoice,
};
use ocs_model::catalog::paper_catalog::{self, CustomPaper, PaperSize, PaperUnits};

use crate::t;
use crate::ui::dropdown_list::pick_list;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form;

/// Sentinel for "no plot style table".
pub const STYLE_NONE: &str = "<none>";

#[derive(Clone, Debug, Eq, PartialEq)]
struct ChoiceItem<T: Clone + Eq> {
    value: T,
    label: String,
}

impl<T: Clone + Eq> fmt::Display for ChoiceItem<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// Messages sent by the MultiPlot modal dialog.
#[derive(Debug, Clone)]
pub enum MultiPlotMsg {
    Open,
    Close,
    PickFromDrawing,
    AddWindow,
    SetDetectMode(FrameDetectMode),
    SetTargetName(String),
    ToggleIncludeNested(bool),
    ToggleMatchSampleSize(bool),
    Scan,
    SetSortOrder(FrameSortOrder),
    SetSortAttribute(String),
    ToggleFrame(usize),
    SelectAll,
    SelectNone,
    MoveUp(usize),
    MoveDown(usize),
    RemoveFrame(usize),
    FocusFrame(usize),
    TogglePreview(bool),
    SetPaper(String),
    SetOrientation(MultiPlotOrientation),
    SetFitToPaper(bool),
    SetScaleInput(String),
    SetCenter(bool),
    SetPlotStyle(String),
    SetOutputMode(MultiPlotOutputMode),
    Publish,
    ExportPdfPath(Option<std::path::PathBuf>),
    ExportFolderPath(Option<std::path::PathBuf>),
    ExportPdfTo(std::path::PathBuf),
    ExportFolderTo(std::path::PathBuf),
    Finished(Result<String, String>),
}

/// Persistent state of the MultiPlot dialog for the active session.
#[derive(Debug, Clone)]
pub struct MultiPlotState {
    pub detect_mode: FrameDetectMode,
    pub target_name: String,
    pub available_blocks: Vec<String>,
    pub available_layers: Vec<String>,
    pub block_choices: Vec<TargetChoice>,
    pub layer_choices: Vec<TargetChoice>,
    pub include_nested: bool,
    pub match_sample_size: bool,
    pub sample_size: Option<[f64; 2]>,
    pub sort_order: FrameSortOrder,
    pub sort_attribute: String,
    pub available_attributes: Vec<String>,
    pub frames: Vec<DetectedFrame>,
    pub focused_frame: Option<usize>,
    pub show_preview: bool,
    pub paper: String,
    pub custom_papers: Vec<CustomPaper>,
    /// The Plot dialog's "Only custom sizes".
    pub only_custom_papers: bool,
    pub orientation: MultiPlotOrientation,
    pub fit_to_paper: bool,
    pub scale_input: String,
    pub center: bool,
    pub plot_style: String,
    pub available_plot_styles: Vec<String>,
    pub output_mode: MultiPlotOutputMode,
    pub status_message: Option<String>,
    pub publishing: bool,
}

impl Default for MultiPlotState {
    fn default() -> Self {
        Self {
            detect_mode: FrameDetectMode::Block,
            target_name: String::new(),
            available_blocks: Vec::new(),
            available_layers: Vec::new(),
            block_choices: Vec::new(),
            layer_choices: Vec::new(),
            include_nested: true,
            match_sample_size: false,
            sample_size: None,
            sort_order: FrameSortOrder::LeftToRightTopToBottom,
            sort_attribute: String::new(),
            available_attributes: Vec::new(),
            frames: Vec::new(),
            focused_frame: None,
            show_preview: true,
            paper: "ISO_A3_(297.00_x_420.00_MM)".to_string(),
            custom_papers: Vec::new(),
            only_custom_papers: false,
            orientation: MultiPlotOrientation::Auto,
            fit_to_paper: true,
            scale_input: "1:100".to_string(),
            center: true,
            plot_style: String::new(),
            available_plot_styles: Vec::new(),
            output_mode: MultiPlotOutputMode::SinglePdf,
            status_message: None,
            publishing: false,
        }
    }
}

/// Render the MultiPlot modal dialog.
pub fn view_window<'a>(
    state: &'a MultiPlotState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let detect_section = detect_section(state);

    let selected_count = state.frames.iter().filter(|f| f.enabled).count();
    let total_count = state.frames.len();
    let summary = format!("{selected_count} / {total_count} {}", t!("frames selected"));

    let sort_row = sort_row(state);

    let frame_toolbar = row![
        button(text(t!("Select all")).size(11))
            .on_press(Message::MultiPlot(MultiPlotMsg::SelectAll))
            .style(button::secondary)
            .padding([3, 9]),
        button(text(t!("Select none")).size(11))
            .on_press(Message::MultiPlot(MultiPlotMsg::SelectNone))
            .style(button::secondary)
            .padding([3, 9]),
        checkbox(state.show_preview)
            .label(t!("Preview on canvas"))
            .on_toggle(|v| Message::MultiPlot(MultiPlotMsg::TogglePreview(v)))
            .size(15)
            .text_size(11),
        Space::new().width(Length::Fill),
        text(summary).size(11).style(muted_style),
    ]
    .spacing(8)
    .align_y(iced::Center);

    let list_body = frame_list(state);

    let list_panel = container(list_body)
        .width(Length::Fill)
        .height(Length::Fill)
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

    let setup_section = setup_section(state);

    let status: Element<'a, Message> = match &state.status_message {
        Some(msg) => text(msg).size(11).style(muted_style).into(),
        None => Space::new().width(0).into(),
    };
    let can_publish = selected_count > 0 && !state.publishing;
    let publish_label = if state.publishing {
        t!("Publishing…")
    } else {
        t!("Publish PDF…")
    };
    let footer = row![
        status,
        Space::new().width(Length::Fill),
        form::dialog_button(t!("Cancel"), Message::MultiPlot(MultiPlotMsg::Close), false),
        form::dialog_button_styled_opt(
            publish_label,
            crate::ui::style::form::on_enter_maybe(
                can_publish.then_some(Message::MultiPlot(MultiPlotMsg::Publish))
            ),
            button::primary,
        ),
    ]
    .spacing(8)
    .align_y(iced::Center);

    container(
        column![
            detect_section,
            form::hdivider(Length::Fill),
            sort_row,
            frame_toolbar,
            list_panel,
            form::hdivider(Length::Fill),
            setup_section,
            footer,
        ]
        .spacing(8)
        .height(Length::Fill),
    )
    .padding(14)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

/// How the frames are found: by a block's name or by a layer.
fn detect_section(state: &MultiPlotState) -> iced::widget::Column<'_, Message> {
    let raw_choices: &[TargetChoice] = match state.detect_mode {
        FrameDetectMode::Block => &state.block_choices,
        FrameDetectMode::Layer => &state.layer_choices,
    };
    let mut target_options: Vec<ChoiceItem<String>> = raw_choices
        .iter()
        .map(|c| ChoiceItem {
            value: c.name.clone(),
            label: c.label.clone(),
        })
        .collect();
    if !state.target_name.is_empty()
        && !target_options
            .iter()
            .any(|o| o.value.eq_ignore_ascii_case(&state.target_name))
    {
        target_options.insert(
            0,
            ChoiceItem {
                value: state.target_name.clone(),
                label: state.target_name.clone(),
            },
        );
    }
    let target_selected = target_options
        .iter()
        .find(|o| o.value.eq_ignore_ascii_case(&state.target_name))
        .cloned();
    let target_label = match state.detect_mode {
        FrameDetectMode::Block => t!("Block name"),
        FrameDetectMode::Layer => t!("Layer name"),
    };

    let quick_pick_row = row![
        form::dialog_button_styled(
            t!("Pick Frame from Drawing…"),
            Message::MultiPlot(MultiPlotMsg::PickFromDrawing),
            button::primary,
        ),
        form::dialog_button(
            t!("+ Add Window…"),
            Message::MultiPlot(MultiPlotMsg::AddWindow),
            false,
        ),
        text(t!("Click a title block or border in Model Space"))
            .size(11)
            .style(muted_style),
    ]
    .spacing(8)
    .align_y(iced::Center);

    let mut detect_section = column![
        quick_pick_row,
        row![
            text(t!("Detect by")).size(11).style(muted_style).width(form::LABEL_WIDTH),
            form::form_radio(
                t!("Blocks (INSERT)"),
                FrameDetectMode::Block,
                Some(state.detect_mode),
                |m| Message::MultiPlot(MultiPlotMsg::SetDetectMode(m)),
            ),
            form::form_radio(
                t!("Layer (Polylines / Lines)"),
                FrameDetectMode::Layer,
                Some(state.detect_mode),
                |m| Message::MultiPlot(MultiPlotMsg::SetDetectMode(m)),
            ),
        ]
        .spacing(12)
        .align_y(iced::Center),
        row![
            text(target_label).size(11).style(muted_style).width(form::LABEL_WIDTH),
            pick_list(target_selected, target_options, |o| o.to_string())
                .placeholder(t!("Select…").into_owned())
                .on_select(|o| Message::MultiPlot(MultiPlotMsg::SetTargetName(o.value)))
                .text_size(12)
                .padding([3, 6])
                .width(Length::Fill),
            checkbox(state.include_nested)
                .label(t!("Nested blocks"))
                .on_toggle(|v| Message::MultiPlot(MultiPlotMsg::ToggleIncludeNested(v)))
                .size(15)
                .text_size(11),
            form::dialog_button(
                t!("Scan Model Space"),
                Message::MultiPlot(MultiPlotMsg::Scan),
                false,
            ),
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(6);

    if state.detect_mode == FrameDetectMode::Layer {
        if let Some([sw, sh]) = state.sample_size {
            let size_label = format!(
                "{}: {} × {}",
                t!("Match sample size (±5%)"),
                format_dim(sw),
                format_dim(sh)
            );
            detect_section = detect_section.push(
                row![
                    Space::new().width(form::LABEL_WIDTH),
                    checkbox(state.match_sample_size)
                        .label(size_label)
                        .on_toggle(|v| Message::MultiPlot(MultiPlotMsg::ToggleMatchSampleSize(v)))
                        .size(15)
                        .text_size(11),
                ]
                .spacing(8)
                .align_y(iced::Center),
            );
        }
    }
    detect_section
}

fn sort_row(state: &MultiPlotState) -> iced::widget::Row<'_, Message> {
    let sort_options = vec![
        ChoiceItem {
            value: FrameSortOrder::LeftToRightTopToBottom,
            label: t!("Left to right, top to bottom").into_owned(),
        },
        ChoiceItem {
            value: FrameSortOrder::TopToBottomLeftToRight,
            label: t!("Top to bottom, left to right").into_owned(),
        },
        ChoiceItem {
            value: FrameSortOrder::ByAttribute,
            label: t!("By block attribute").into_owned(),
        },
        ChoiceItem {
            value: FrameSortOrder::Manual,
            label: t!("Manual").into_owned(),
        },
    ];
    let sort_selected = sort_options
        .iter()
        .find(|o| o.value == state.sort_order)
        .cloned();
    let mut sort_row = row![
        text(t!("Page order")).size(11).style(muted_style).width(form::LABEL_WIDTH),
        pick_list(sort_selected, sort_options, |o| o.to_string())
            .on_select(|o| Message::MultiPlot(MultiPlotMsg::SetSortOrder(o.value)))
            .text_size(11)
            .padding([3, 6])
            .width(Length::FillPortion(2)),
    ]
    .spacing(8)
    .align_y(iced::Center);

    if !state.available_attributes.is_empty() {
        let mut attr_opts = vec![ChoiceItem {
            value: String::new(),
            label: t!("<auto>").into_owned(),
        }];
        for tag in &state.available_attributes {
            attr_opts.push(ChoiceItem {
                value: tag.clone(),
                label: tag.clone(),
            });
        }
        let attr_sel = attr_opts
            .iter()
            .find(|o| o.value == state.sort_attribute)
            .cloned();
        sort_row = sort_row.push(
            pick_list(attr_sel, attr_opts, |o| o.to_string())
                .on_select(|o| Message::MultiPlot(MultiPlotMsg::SetSortAttribute(o.value)))
                .text_size(11)
                .padding([3, 6])
                .width(Length::FillPortion(1)),
        );
    }
    sort_row
}

fn frame_list<'a>(state: &'a MultiPlotState) -> Element<'a, Message> {
    let total_count = state.frames.len();
    let frame_rows: Vec<Element<'a, Message>> = state
        .frames
        .iter()
        .enumerate()
        .map(|(idx, frame)| {
            let focused = state.focused_frame == Some(idx);
            let deg = frame.rotation.to_degrees().round() as i32;
            let dim_label = if deg.abs() > 0 {
                format!("{} × {} · {deg}°", format_dim(frame.width), format_dim(frame.height))
            } else {
                format!("{} × {}", format_dim(frame.width), format_dim(frame.height))
            };
            let up_btn = button(crate::ui::icons::themed_arrow_up(10.0))
                .on_press_maybe((idx > 0).then_some(Message::MultiPlot(MultiPlotMsg::MoveUp(idx))))
                .style(button::secondary)
                .padding([2, 6]);
            let down_btn = button(crate::ui::icons::themed_arrow_down(10.0))
                .on_press_maybe(
                    (idx + 1 < total_count)
                        .then_some(Message::MultiPlot(MultiPlotMsg::MoveDown(idx))),
                )
                .style(button::secondary)
                .padding([2, 6]);
            let focus_btn = button(text(t!("View")).size(10))
                .on_press(Message::MultiPlot(MultiPlotMsg::FocusFrame(idx)))
                .style(button::secondary)
                .padding([2, 8]);

            let remove_btn = button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 10.0))
                .on_press(Message::MultiPlot(MultiPlotMsg::RemoveFrame(idx)))
                .style(button::secondary)
                .padding([2, 6]);

            let row_content = row![
                checkbox(frame.enabled)
                    .label(format!("#{}  {}", idx + 1, frame.label))
                    .on_toggle(move |_| Message::MultiPlot(MultiPlotMsg::ToggleFrame(idx)))
                    .size(15)
                    .text_size(12)
                    .width(Length::Fill),
                text(dim_label).size(11).style(muted_style),
                focus_btn,
                up_btn,
                down_btn,
                remove_btn,
            ]
            .spacing(6)
            .align_y(iced::Center);

            mouse_area(
                container(row_content)
                    .padding([5, 8])
                    .width(Length::Fill)
                    .style(move |theme: &Theme| container::Style {
                        background: focused.then_some(Background::Color(
                            theme.palette().primary.weak.color,
                        )),
                        ..Default::default()
                    }),
            )
            .on_press(Message::MultiPlot(MultiPlotMsg::FocusFrame(idx)))
            .into()
        })
        .collect();

    if frame_rows.is_empty() {
        container(
            text(t!(
                "No frames yet. Click 'Pick Frame from Drawing…' and click any title block or border, or use '+ Add Window…'."
            ))
            .size(11)
            .style(muted_style),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    } else {
        scrollable(column(frame_rows).spacing(1))
            .height(Length::Fill)
            .into()
    }
}

/// Paper, plot style, scale and where the sheets go.
fn setup_section(state: &MultiPlotState) -> iced::widget::Column<'_, Message> {
    let selected_paper = paper_catalog::resolve(&state.paper)
        .unwrap_or_else(|| PaperSize::custom(297.0, 420.0, PaperUnits::Millimeters));
    let customs: Vec<PaperSize> = state.custom_papers.iter().map(|c| c.paper()).collect();
    let (sorted_papers, chosen_paper) =
        paper_catalog::picker_list(
            if state.only_custom_papers && !customs.is_empty() {
                Vec::new()
            } else {
                paper_catalog::catalog().to_vec()
            },
            &customs,
            &selected_paper,
        );
    let paper_opts: Vec<ChoiceItem<String>> = sorted_papers
        .iter()
        .map(|p| ChoiceItem {
            value: p.canonical.to_string(),
            label: p.display(),
        })
        .collect();
    let paper_sel = ChoiceItem {
        value: chosen_paper.canonical.to_string(),
        label: chosen_paper.display(),
    };

    let orient_opts = vec![
        ChoiceItem {
            value: MultiPlotOrientation::Auto,
            label: t!("Auto (match frame)").into_owned(),
        },
        ChoiceItem {
            value: MultiPlotOrientation::Landscape,
            label: t!("Landscape").into_owned(),
        },
        ChoiceItem {
            value: MultiPlotOrientation::Portrait,
            label: t!("Portrait").into_owned(),
        },
    ];
    let orient_sel = orient_opts
        .iter()
        .find(|o| o.value == state.orientation)
        .cloned();

    let mut style_opts = vec![ChoiceItem {
        value: String::new(),
        label: STYLE_NONE.to_string(),
    }];
    for s in &state.available_plot_styles {
        style_opts.push(ChoiceItem {
            value: s.clone(),
            label: s.clone(),
        });
    }
    let style_sel = style_opts
        .iter()
        .find(|o| o.value.eq_ignore_ascii_case(&state.plot_style))
        .cloned()
        .or_else(|| style_opts.first().cloned());

    let scale_input = text_input("1:100", &state.scale_input)
        .size(11)
        .padding([3, 6])
        .width(84);
    let scale_input = if state.fit_to_paper {
        scale_input
    } else {
        scale_input.on_input(|v| Message::MultiPlot(MultiPlotMsg::SetScaleInput(v)))
    };

    #[cfg(not(target_arch = "wasm32"))]
    let output_row = row![
        text(t!("Output")).size(11).style(muted_style).width(form::LABEL_WIDTH),
        form::form_radio(
            t!("Single multi-page PDF"),
            MultiPlotOutputMode::SinglePdf,
            Some(state.output_mode),
            |m| Message::MultiPlot(MultiPlotMsg::SetOutputMode(m)),
        ),
        form::form_radio(
            t!("Individual PDFs (folder)"),
            MultiPlotOutputMode::IndividualPdfs,
            Some(state.output_mode),
            |m| Message::MultiPlot(MultiPlotMsg::SetOutputMode(m)),
        ),
    ]
    .spacing(12)
    .align_y(iced::Center);
    #[cfg(target_arch = "wasm32")]
    let output_row = row![
        text(t!("Output")).size(11).style(muted_style).width(form::LABEL_WIDTH),
        text(t!("Single multi-page PDF")).size(11),
    ]
    .spacing(12)
    .align_y(iced::Center);

    column![
        row![
            text(t!("Paper size")).size(11).style(muted_style).width(form::LABEL_WIDTH),
            pick_list(Some(paper_sel), paper_opts, |o| o.to_string())
                .on_select(|o| Message::MultiPlot(MultiPlotMsg::SetPaper(o.value)))
                .text_size(11)
                .padding([3, 6])
                .width(Length::FillPortion(3)),
            text(t!("Orientation")).size(11).style(muted_style),
            pick_list(orient_sel, orient_opts, |o| o.to_string())
                .on_select(|o| Message::MultiPlot(MultiPlotMsg::SetOrientation(o.value)))
                .text_size(11)
                .padding([3, 6])
                .width(Length::FillPortion(2)),
        ]
        .spacing(8)
        .align_y(iced::Center),
        row![
            text(t!("Scale")).size(11).style(muted_style).width(form::LABEL_WIDTH),
            checkbox(state.fit_to_paper)
                .label(t!("Fit to paper"))
                .on_toggle(|v| Message::MultiPlot(MultiPlotMsg::SetFitToPaper(v)))
                .size(15)
                .text_size(11),
            scale_input,
            checkbox(state.center)
                .label(t!("Center on paper"))
                .on_toggle(|v| Message::MultiPlot(MultiPlotMsg::SetCenter(v)))
                .size(15)
                .text_size(11),
            Space::new().width(Length::Fill),
            text(t!("Plot style")).size(11).style(muted_style),
            pick_list(style_sel, style_opts, |o| o.to_string())
                .on_select(|o| Message::MultiPlot(MultiPlotMsg::SetPlotStyle(o.value)))
                .text_size(11)
                .padding([3, 6])
                .width(150),
        ]
        .spacing(8)
        .align_y(iced::Center),
        output_row,
    ]
    .spacing(6)
}
