//! One layer's row in the table: a cell for each column.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn layer_row<'a>(
    layer: &'a Layer,
    is_selected: bool,
    is_current: bool,
    is_editing: bool,
    edit_buf: &'a str,
    color_picker_open: bool,
    trans_buf: Option<&'a str>,
    desc_buf: Option<&'a str>,
    lt_combo: Option<&'a combo_box::State<LinetypeItem>>,
    lw_combo_state: Option<&'a combo_box::State<LwItem>>,
    vp_cols: &'a [VpCol],
    active_vp: Option<Handle>,
    linetype_items: &'a [LinetypeItem],
    name_col_w: f32,
    col_w: &HashMap<LayerSortCol, f32>,
    columns: &[LayerSortCol],
    eye_on: bool,
    plot_styles: Option<&'a [(String, Handle)]>,
    is_anchor: bool,
) -> Element<'a, Message> {
    let w = |col: LayerSortCol| Length::Fixed(column_width(col_w, col));
    // #22: messages carry the layer name (resolved at dispatch time) so a
    // resort between view() and the handler cannot mistarget the row.
    let lname = layer.name.clone();

    let vis_svg = crate::ui::icons::layer_visible(layer.visible);
    let frz_svg = crate::ui::icons::layer_freeze(layer.frozen);
    let lck_svg = crate::ui::icons::layer_lock(layer.locked);
    let plot_btn = plot_button(layer);

    let status_cell = status_cell(layer, is_current);

    // Name cell
    let name_cell = name_cell(layer, is_editing, edit_buf, name_col_w);

    // Color cell — looks like a combo_box input; click opens swatch dropdown below row.
    // Shared colour selector. Layers carry a concrete colour (no ByLayer /
    // ByBlock); true colours stay RGB instead of being collapsed to ACI 7.
    let color_cell = color_cell(layer, color_picker_open, w(LayerSortCol::Color));

    // Linetype cell — uses LinetypeItem (with ASCII art) same as Properties panel
    let lt_cell = linetype_cell(layer, lt_combo, w(LayerSortCol::Linetype));

    // Lineweight cell
    let lw_cell = lineweight_cell(layer, lw_combo_state, w(LayerSortCol::Lineweight));

    // Transparency cell: typing only fills the field; Enter or leaving it
    // applies the value as one undo step.
    let trans_cell = transparency_cell(layer, trans_buf, w(LayerSortCol::Transparency));

    // Description: typed like the transparency, applied on Enter or leaving.
    let desc_cell = description_cell(layer, desc_buf, w(LayerSortCol::Description));

    // Objects: the count, and how many sit inside blocks when some do.
    let objects_cell = objects_cell(layer, w(LayerSortCol::Objects));

    // The eye: this layer's objects lit in the drawing, the selection kept.
    let eye = eye_button(layer, eye_on);
    let mut row_content = row![
        status_cell,
        name_cell,
        container(eye).width(COL_EYE).align_x(iced::Center),
    ]
    .spacing(km::TOOL_GAP)
    .width(Fill)
    .align_y(iced::Center);
    // The movable columns, in the chosen order.
    let mut cells: Vec<(LayerSortCol, Element<'a, Message>)> = vec![
        (
            LayerSortCol::On,
            container(svg_btn(vis_svg, Message::Layer(LayerMsg::ToggleVisible(lname.clone()))))
                .width(w(LayerSortCol::On))
                .align_x(iced::Center)
                .into(),
        ),
        (
            LayerSortCol::Freeze,
            container(svg_btn(frz_svg, Message::Layer(LayerMsg::ToggleFreeze(lname.clone()))))
                .width(w(LayerSortCol::Freeze))
                .align_x(iced::Center)
                .into(),
        ),
        (
            LayerSortCol::Lock,
            container(svg_btn(lck_svg, Message::Layer(LayerMsg::ToggleLock(lname.clone()))))
                .width(w(LayerSortCol::Lock))
                .align_x(iced::Center)
                .into(),
        ),
        (
            LayerSortCol::Plot,
            container(plot_btn)
                .width(w(LayerSortCol::Plot))
                .align_x(iced::Center)
                .into(),
        ),
        (LayerSortCol::Color, color_cell),
        (LayerSortCol::Linetype, lt_cell),
        (LayerSortCol::Lineweight, lw_cell),
        (LayerSortCol::Transparency, trans_cell),
        (
            LayerSortCol::PlotStyle,
            plot_style_cell(layer, plot_styles, is_anchor, w(LayerSortCol::PlotStyle)),
        ),
        (LayerSortCol::Description, desc_cell),
        (LayerSortCol::Objects, objects_cell),
    ];
    // Per-viewport freeze columns
    let mut vp_groups: Vec<Element<'a, Message>> = Vec::new();
    for (vp_idx, vp_col) in vp_cols.iter().enumerate() {
        if active_vp.is_some_and(|h| h != vp_col.handle) {
            continue;
        }
        vp_groups.push(vp_group(layer, vp_idx, vp_col, active_vp.is_some(), linetype_items));
    }
    // In an active viewport its overrides come right after the name, as the
    // header has them (#4055).
    if active_vp.is_some() {
        for group in vp_groups.drain(..) {
            row_content = row_content.push(group);
        }
    }
    for col in columns {
        if let Some(at) = cells.iter().position(|(c, _)| c == col) {
            let (_, cell) = cells.swap_remove(at);
            row_content = row_content.push(cell);
        }
    }
    for group in vp_groups {
        row_content = row_content.push(group);
    }

    row_content = row_content.push(iced::widget::Space::new().width(Fill));

    mouse_area(
        container(row_content)
            .style(move |theme: &Theme| container::Style {
                background: is_selected.then(|| Background::Color(chrome::row_selected(theme))),
                text_color: Some(chrome::text(theme)),
                ..Default::default()
            })
            .padding(Padding::ZERO.left(km::CELL_PAD_X).right(km::CELL_PAD_X))
            .height(Length::Fixed(ROW_H))
            .width(Fill),
    )
    .on_press(Message::Layer(LayerMsg::Select(lname)))
    .on_release(Message::Layer(LayerMsg::DragEnd))
    .into()
}

fn svg_btn<'a>(bytes: &'static [u8], on_press: Message) -> Element<'a, Message> {
    button(crate::ui::icons::semantic(bytes, ICON_SZ))
        .on_press(on_press)
        // Every layer has these buttons, so Tab passes over them and
        // stops only on the fields of a row.
        .focusable(false)
        .style(kit::cell_button_style)
        .padding(Padding::ZERO.left(km::CELL_PAD_X).right(km::CELL_PAD_X))
        .height(Length::Fixed(ROW_H))
        .into()
}

fn plot_button(layer: &Layer) -> Element<'_, Message> {
    let plot_icon: Element<'_, Message> = if layer.plottable {
        crate::ui::icons::themed(crate::ui::icons::PRINT, ICON_SZ)
    } else {
        // The cross lies on the printer's corner: beside it, it pushed the
        // printer out of the column's middle.
        iced::widget::stack![
            crate::ui::icons::themed(crate::ui::icons::PRINT, ICON_SZ),
            container(crate::ui::icons::themed_danger(crate::ui::icons::CLOSE, ICON_SZ * 0.65))
                .align_right(ICON_SZ)
                .align_bottom(ICON_SZ),
        ]
        .into()
    };

    button(plot_icon)
        .on_press(Message::Layer(LayerMsg::TogglePlot(layer.name.clone())))
        .focusable(false)
        .style(kit::cell_button_style)
        .padding(Padding::ZERO.left(km::CELL_PAD_X).right(km::CELL_PAD_X))
        .height(Length::Fixed(ROW_H))
        .into()
}

fn eye_button(layer: &Layer, eye_on: bool) -> iced::widget::Button<'_, Message> {
    button(if eye_on {
        crate::ui::icons::themed_primary(crate::ui::icons::EYE, km::BAR_ICON)
    } else {
        crate::ui::icons::themed_disabled(crate::ui::icons::EYE, km::BAR_ICON)
    })
    .on_press(Message::Layer(LayerMsg::Eye(layer.name.clone())))
    .focusable(false)
    .width(km::BAR_BUTTON)
    .height(km::BAR_BUTTON)
    .padding((km::BAR_BUTTON - km::BAR_ICON) / 2.0)
    .style(kit::flat_button_style(eye_on))
}

fn status_cell(layer: &Layer, is_current: bool) -> Element<'_, Message> {
    // Current: a tick; with objects: a dot; empty: a ring (#2610).
    let status_dot: Element<'_, Message> = if is_current {
        crate::ui::icons::themed(crate::ui::icons::CHECK, km::BAR_ICON)
    } else {
        let filled = layer.objects > 0;
        container(
            iced::widget::Space::new()
                .width(km::DIRTY_DOT)
                .height(km::DIRTY_DOT),
        )
        .style(move |theme: &Theme| {
            let ink = chrome::muted(theme);
            container::Style {
                background: filled.then_some(Background::Color(ink)),
                border: Border {
                    color: ink,
                    width: km::line(),
                    radius: (km::DIRTY_DOT / 2.0).into(),
                },
                ..Default::default()
            }
        })
        .into()
    };
    // A double click on the status makes the layer current.
    mouse_area(
        container(status_dot)
            .width(COL_STATUS)
            .height(Length::Fixed(ROW_H))
            .align_x(iced::Center)
            .align_y(iced::Center),
    )
    .on_double_click(Message::Layer(LayerMsg::SetCurrent))
    .into()
}

fn name_cell<'a>(
    layer: &'a Layer,
    is_editing: bool,
    edit_buf: &'a str,
    name_col_w: f32,
) -> Element<'a, Message> {
    if is_editing {
        text_input("", edit_buf)
            .id(rename_input_id())
            .on_input(|v0| Message::Layer(LayerMsg::RenameEdit(v0)))
            .on_submit(Message::Layer(LayerMsg::RenameCommit))
            .size(ui_text::UI)
            .line_height(ui_line())
            .padding(kit::FIELD_PAD)
            .style(kit::field_style)
            .width(Length::Fixed(name_col_w))
            .into()
    } else {
        // Roughly the characters that fit the column (~6 px a glyph): a
        // longer name gets its full text as a tooltip.
        let name_budget = ((name_col_w / 6.0) as usize).max(8);
        // One line, cut with "…" in the middle: a wrapped name spilled into
        // the rows below (#2251), and names that differ only at the end
        // still read apart.
        // A click selects the row like the rest of it (Ctrl/Shift extend);
        // a double click or F2 renames (#2610).
        let name_btn = mouse_area(
            container(
                kit::one_line_middle(text(layer.name.as_str()))
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .width(Fill),
            )
            .clip(true)
            .padding(kit::FIELD_PAD)
            .height(Length::Fixed(ROW_H))
            .width(Length::Fixed(name_col_w)),
        )
        .on_press(Message::Layer(LayerMsg::Select(layer.name.clone())))
        .on_double_click(Message::Layer(LayerMsg::RenameStart(layer.name.clone())));
        // When the name is truncated, reveal the full text on hover so the
        // user can still read it without widening the column.
        if layer.name.chars().count() > name_budget {
            crate::ui::kit::tooltip(
                name_btn,
                layer.name.clone(),
                crate::ui::kit::TipPosition::FollowCursor,
            )
        } else {
            name_btn.into()
        }
    }
}

fn color_cell(
    layer: &Layer,
    color_picker_open: bool,
    width: Length,
) -> Element<'_, Message> {
    container(crate::ui::color_select::color_selector_with_name(
        layer.color,
        layer.color_name.as_deref(),
        color_picker_open,
        crate::ui::color_select::ColorExtras {
            by_layer: false,
            by_block: false,
            flat: true,
            ..Default::default()
        },
        |v0| Message::Layer(LayerMsg::ColorSet(v0)),
        Message::Layer(LayerMsg::ColorPickerToggle(layer.name.clone())),
        Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
            crate::ui::messages::ColorPickTarget::Layer(layer.name.clone()),
            layer.color,
        )),
    ))
    .width(width)
    .into()
}

fn linetype_cell<'a>(
    layer: &'a Layer,
    lt_combo: Option<&'a combo_box::State<LinetypeItem>>,
    width: Length,
) -> Element<'a, Message> {
    let cur_lt_item = LinetypeItem {
        name: layer.linetype.clone(),
        art: String::new(), // art comes from combo state items; just match by name
    };
    if let Some(state) = lt_combo {
        crate::ui::wide_menu::wide_menu(
            combo_box(
                state,
                t!("linetype").as_ref(),
                Some(&cur_lt_item),
                |item: LinetypeItem| Message::Layer(LayerMsg::LinetypeSet(item.name)),
            )
            .size(ui_text::UI)
            .line_height(ui_line())
            .padding(kit::FIELD_PAD)
            .width(width)
            .input_style(cell_field_style)
            .menu_style(kit::pick_menu_style),
            LINETYPE_MENU_W,
        )
    } else {
        mouse_area(
            kit::one_line(text(layer.linetype.as_str()))
                .size(ui_text::UI)
                .line_height(ui_line())
                .style(muted_style)
                .width(width),
        )
        .on_press(Message::Layer(LayerMsg::SelectToEdit(layer.name.clone())))
        .into()
    }
}

fn lineweight_cell<'a>(
    layer: &'a Layer,
    lw_combo_state: Option<&'a combo_box::State<LwItem>>,
    width: Length,
) -> Element<'a, Message> {
    let cur_lw_item = LwItem(layer.lineweight);
    if let Some(state) = lw_combo_state {
        combo_box(
            state,
            t!("lineweight").as_ref(),
            Some(&cur_lw_item),
            |item: LwItem| Message::Layer(LayerMsg::LineweightSet(item.0)),
        )
        .size(ui_text::UI)
        .line_height(ui_line())
        .padding(kit::FIELD_PAD)
        .width(width)
        .input_style(cell_field_style)
        .menu_style(kit::pick_menu_style)
        .into()
    } else {
        mouse_area(
            kit::one_line(text(cur_lw_item.to_string()))
                .size(ui_text::UI)
                .line_height(ui_line())
                .style(muted_style)
                .width(width),
        )
        .on_press(Message::Layer(LayerMsg::SelectToEdit(layer.name.clone())))
        .into()
    }
}

fn transparency_cell<'a>(
    layer: &'a Layer,
    trans_buf: Option<&'a str>,
    width: Length,
) -> Element<'a, Message> {
    let trans_str = trans_buf.map_or_else(|| layer.transparency.to_string(), str::to_owned);
    let lname_trans = layer.name.clone();
    let mut trans_cell = text_input("0", &trans_str)
        .on_input(move |s| Message::Layer(LayerMsg::TransparencyEdit(lname_trans.clone(), s)))
        .on_submit(Message::Layer(LayerMsg::TransparencyCommit))
        .size(ui_text::UI)
        .line_height(ui_line())
        .padding(kit::FIELD_PAD)
        .style(cell_field_style)
        .width(width);
    if trans_buf.is_some() {
        trans_cell = trans_cell.id(transparency_input_id());
    }
    trans_cell.into()
}

fn description_cell<'a>(
    layer: &'a Layer,
    desc_buf: Option<&'a str>,
    width: Length,
) -> Element<'a, Message> {
    let desc_str = desc_buf.unwrap_or(layer.description.as_str());
    let lname_desc = layer.name.clone();
    let mut desc_cell = text_input("—", desc_str)
        .on_input(move |s| Message::Layer(LayerMsg::DescriptionEdit(lname_desc.clone(), s)))
        .on_submit(Message::Layer(LayerMsg::DescriptionCommit))
        .size(ui_text::UI)
        .line_height(ui_line())
        .padding(kit::FIELD_PAD)
        .style(cell_field_style)
        .width(width);
    if desc_buf.is_some() {
        desc_cell = desc_cell.id(description_input_id());
    }
    desc_cell.into()
}

fn objects_cell(layer: &Layer, width: Length) -> Element<'_, Message> {
    let objects_text = kit::one_line(text(layer.objects.to_string()))
        .size(ui_text::UI)
        .line_height(ui_line())
        .width(width)
        .align_x(iced::alignment::Horizontal::Right);
    if layer.in_blocks > 0 {
        crate::ui::kit::tooltip(
            objects_text,
            crate::tf!("{} of them in blocks", layer.in_blocks),
            crate::ui::kit::TipPosition::FollowCursor,
        )
    } else {
        objects_text.into()
    }
}

/// A viewport's columns in a layer's row: freeze and colour, and in the active
/// viewport the linetype, lineweight and transparency.
fn vp_group<'a>(
    layer: &'a Layer,
    vp_idx: usize,
    vp_col: &VpCol,
    active: bool,
    linetype_items: &[LinetypeItem],
) -> Element<'a, Message> {
    let is_vp_frozen = layer.vp_frozen.get(vp_idx).copied().unwrap_or(false);
    let vp_frz_svg = crate::ui::icons::layer_vp_freeze(is_vp_frozen);
    // The viewport's colour for this layer: its override, else the layer's.
    let vp_color = layer.vp_colors.get(vp_idx).copied().flatten();
    let shown = vp_color.unwrap_or(layer.color);
    let vp_color_btn = button(crate::ui::color_select::swatch(iced_color_from_acad(
        &shown,
    )))
    .on_press(Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
        crate::ui::messages::ColorPickTarget::LayerViewport(layer.name.clone(), vp_col.handle),
        shown,
    )))
    .focusable(false)
    .padding(km::LINE * 2.0)
    .style(button::text);
    let exceptions = layer
        .vp_exceptions
        .get(vp_idx)
        .map_or(&[][..], Vec::as_slice);
    let mut group = row![
        container(marked(
            svg_btn(
                vp_frz_svg,
                Message::Layer(LayerMsg::ToggleVpFreeze(layer.name.clone(), vp_idx)),
            ),
            exceptions,
            &[Exception::Frozen],
        ))
        .width(Length::Fixed(COL_ICON))
        .align_x(iced::Center),
        container(marked(
            vp_color_btn,
            exceptions,
            colour_cell_shows(active),
        ))
        .width(Length::Fixed(COL_ICON))
        .align_x(iced::Center),
    ]
    .spacing(km::TOOL_GAP)
    .align_y(iced::Center);
    // In the active viewport: its linetype, lineweight and transparency
    // for the layer, the layer's own where it has no override.
    if active {
        let (n1, n2, n3) = (layer.name.clone(), layer.name.clone(), layer.name.clone());
        let lt = layer.vp_linetypes.get(vp_idx).cloned().flatten().unwrap_or_else(|| layer.linetype.clone());
        let names: Vec<String> = linetype_items
            .iter()
            .map(|i| i.name.clone())
            .filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("ByLayer") && !n.eq_ignore_ascii_case("ByBlock"))
            .collect();
        let lw = layer.vp_lineweights.get(vp_idx).copied().flatten().unwrap_or(layer.lineweight);
        let weights: Vec<LwItem> = lw_options()
            .into_iter()
            .filter(|i| !matches!(i.0, LineWeight::ByLayer | LineWeight::ByBlock))
            .collect();
        let tr = layer.vp_transparency.get(vp_idx).copied().flatten().unwrap_or(layer.transparency);
        let amounts: Vec<i32> = (0..=90).step_by(10).collect();
        group = group
            .push(marked(
                crate::ui::dropdown_list::pick_list(Some(lt), names, |n: &String| n.clone())
                    .on_select(move |n| Message::Layer(LayerMsg::VpLinetypeSet(n1.clone(), vp_idx, n)))
                    .text_size(ui_text::UI)
                    .padding(kit::FIELD_PAD)
                    .width(Length::Fixed(VP_LINETYPE_W)),
                exceptions,
                &[Exception::Linetype],
            ))
            .push(marked(
                crate::ui::dropdown_list::pick_list(Some(LwItem(lw)), weights, |i: &LwItem| i.to_string())
                    .on_select(move |i: LwItem| Message::Layer(LayerMsg::VpLineweightSet(n2.clone(), vp_idx, i.0)))
                    .text_size(ui_text::UI)
                    .padding(kit::FIELD_PAD)
                    .width(Length::Fixed(VP_LINEWEIGHT_W)),
                exceptions,
                &[Exception::Lineweight],
            ))
            .push(marked(
                crate::ui::dropdown_list::pick_list(Some(tr), amounts, |v: &i32| v.to_string())
                    .on_select(move |v| Message::Layer(LayerMsg::VpTransparencySet(n3.clone(), vp_idx, v)))
                    .text_size(ui_text::UI)
                    .padding(kit::FIELD_PAD)
                    .width(Length::Fixed(VP_TRANSPARENCY_W)),
                exceptions,
                &[Exception::Transparency],
            ));
    }
    group.into()
}

/// A table cell's field: plain text until hovered or typed in (#2610
/// mockup), then a field.
fn cell_field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = kit::field_style(theme, status);
    style.background = Background::Color(Color::TRANSPARENT);
    if matches!(
        status,
        text_input::Status::Active | text_input::Status::Disabled
    ) {
        style.border.color = Color::TRANSPARENT;
    }
    style
}

/// The Plot Style cell: the layer's named style, a list of the drawing's
/// styles on the anchor row, or in a colour-dependent drawing the colour's
/// style, greyed. A dependent layer whose style differs from its reference's
/// is marked overridden.
fn plot_style_cell<'a>(
    layer: &'a Layer,
    plot_styles: Option<&'a [(String, Handle)]>,
    is_anchor: bool,
    width: Length,
) -> Element<'a, Message> {
    let Some(styles) = plot_styles else {
        let label = match layer.color {
            AcadColor::Index(index) => format!("Color_{index}"),
            _ => String::new(),
        };
        return kit::one_line(text(label))
            .size(ui_text::UI)
            .line_height(ui_line())
            .style(muted_style)
            .width(width)
            .into();
    };
    let current = styles
        .iter()
        .find(|(_, handle)| *handle == layer.plot_style_handle)
        .map_or("Normal", |(name, _)| name.as_str());
    let overridden = layer
        .xref_plot_style
        .as_deref()
        .is_some_and(|own| !own.eq_ignore_ascii_case(current));
    let cell: Element<'a, Message> = if is_anchor {
        let mut names: Vec<String> = styles.iter().map(|(name, _)| name.clone()).collect();
        if !names.iter().any(|name| name == "Normal") {
            names.insert(0, "Normal".to_string());
        }
        crate::ui::dropdown_list::pick_list(Some(current.to_string()), names, |name| name.clone())
            .on_select(|name: String| Message::Layer(LayerMsg::PlotStyleSet(name)))
            .text_size(ui_text::UI)
            .padding(kit::FIELD_PAD)
            .width(width)
            .into()
    } else {
        let label = if overridden {
            format!("{current} *")
        } else {
            current.to_string()
        };
        mouse_area(
            kit::one_line(text(label))
                .size(ui_text::UI)
                .line_height(ui_line())
                .width(width),
        )
        .on_press(Message::Layer(LayerMsg::SelectToEdit(layer.name.clone())))
        .into()
    };
    if overridden {
        crate::ui::kit::tooltip(
            cell,
            t!("Overridden in this drawing"),
            crate::ui::kit::TipPosition::Bottom,
        )
    } else {
        cell
    }
}
