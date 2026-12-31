//! The MText editor: over the drawing in place, in a table cell or in a window.

use super::*;
use iced::widget::column;
use crate::app::mtext_editor::{MTextEditorState, ValueOrigin};

/// MTEXTFIXED 2: a text whose height shows under this many pixels is edited
/// at [`MTEXT_READABLE_PX`] instead; larger text keeps its drawing size.
pub(in crate::app) const MTEXT_READABLE_BELOW_PX: f32 = 5.5;

pub(in crate::app) const MTEXT_READABLE_PX: f32 = 12.0;

// Used only until the shared modal sensor reports the first real layout width.
const MTEXT_EDITOR_FALLBACK_WIDTH: f32 = 660.0;

pub(in crate::app) const MTEXT_EDITOR_WRITING_WIDTH: f32 =
    MTEXT_EDITOR_FALLBACK_WIDTH - 2.0 * MTEXT_PREVIEW_PAD;

/// The editor never shrinks below its two toolbar rows and a few lines of
/// text; a smaller window still caps it.
pub(super) const MTEXT_EDITOR_MIN_SIZE: Size = Size::new(900.0, 370.0);

/// The existing text surface projected into a table cell at drawing scale.
pub(in crate::app) fn table_cell_editor_overlay(
    ed: &MTextEditorState,
    cell: crate::app::table_cell_edit::CellCanvas,
    size: (f32, f32),
    field_display: bool,
) -> Element<'static, Message> {
    let angle = ed.rotation_input_value().unwrap_or(0.0) as f32;
    let prog = MTextPreview {
        segments: mtext_preview_segments(ed),
        fills: mtext_preview_fills(ed),
        boxes: ed.glyph_boxes.clone(),
        sel: ed.sel,
        caret: ed.caret,
        caret_on: ed.caret_blink_on,
        minx: 0.0,
        miny: 0.0,
        scale: 1.0,
        content_h: size.1,
        ruler: None,
        tabs: Vec::new(),
        rotation: (angle.cos(), angle.sin()),
        cell: Some(cell),
        inplace: false,
        translucent: false,
        marks: ed_marks(ed),
        fields: ed_fields(ed, field_display),
        highlight: ed_highlight(),
        background: false,
    };
    crate::ui::ime_zone::ime_zone(
        iced::widget::canvas(prog).width(size.0).height(size.1),
        |v0| Message::CommandLine(CommandLineMsg::AppendChar(v0)),
    )
}

/// The screen axes of one drawing unit along X and Y (`x`, `y`, pixels, y
/// down) made level on the screen, at the same size and handedness: the
/// frame the in-place editor lays a text out in when it is not WYSIWYG
/// (MTEXTFIXED 2). In a view turned about Z (DVIEW twist, a turned UCS
/// view) the drawing's X is not across the screen, and a level text was
/// shown turned with it.
pub(in crate::app) fn level_on_screen(x: Vector, y: Vector) -> (Vector, Vector) {
    let size = x.x.hypot(x.y);
    let mirrored = x.x * y.y - x.y * y.x > 0.0;
    (
        Vector::new(size, 0.0),
        Vector::new(0.0, if mirrored { size } else { -size }),
    )
}

/// The angle the in-place editor shows the text at: its own, or level when
/// the editor is not WYSIWYG (MTEXTFIXED 2).
pub(in crate::app) fn editor_angle(ed: &MTextEditorState) -> f32 {
    if crate::app::mtext_prefs::prefs().wysiwyg {
        ed.rotation_input_value().unwrap_or(0.0) as f32
    } else {
        0.0
    }
}

/// The editing surface with the tag under text the editor just changed and
/// the right-click menu; a press outside an open menu closes it.
fn with_editor_menus<'a>(
    ed: &MTextEditorState,
    cell: crate::app::table_cell_edit::CellCanvas,
    angle: f32,
    bottom_inset: f32,
    toolbar_setting_on: bool,
    surface: Element<'a, Message>,
) -> Element<'a, Message> {
    let (sin, cos) = angle.sin_cos();
    let place = |u: f32, v: f32| cell.project(u * cos - v * sin, u * sin + v * cos);
    let tag = mtext_menu::context::smart_tag(ed, place);
    let menu = mtext_menu::context::context_menu(ed, toolbar_setting_on);
    if tag.is_none() && menu.is_none() {
        return surface;
    }
    let mut layers = stack![surface];
    if let Some((at, tag)) = tag {
        layers = layers.push(position_canvas_overlay(at, tag));
    }
    if let Some((at, panel)) = menu {
        layers = layers
            .push(
                mouse_area(iced::widget::Space::new().width(Fill).height(Fill))
                    .on_press(Message::MText(MTextMsg::ContextClose))
                    .on_right_press(Message::MText(MTextMsg::ContextClose)),
            )
            .push(position_canvas_overlay_clamped(at, bottom_inset, Vector::ZERO, panel));
    }
    layers.into()
}

/// What the in-place editor shows around and in the text.
#[derive(Clone, Copy)]
pub(in crate::app) struct InplaceShown {
    /// The formatting toolbar.
    pub toolbar: bool,
    /// The setting that turns the toolbar on (MTEXTTOOLBAR 1).
    pub toolbar_setting_on: bool,
    /// Fields on a grey background.
    pub fields: bool,
}

/// A drawing-scale editing surface and a separate formatting toolbar.
pub(in crate::app) fn mtext_inplace_overlay<'a>(
    ed: &'a MTextEditorState,
    styles: Vec<String>,
    cell: crate::app::table_cell_edit::CellCanvas,
    size: (f32, f32),
    shown: InplaceShown,
    bottom_inset: f32,
) -> Element<'a, Message> {
    let InplaceShown { toolbar: show_toolbar, toolbar_setting_on, fields: field_display } = shown;
    let angle = editor_angle(ed);
    let prog = MTextPreview {
        segments: mtext_preview_segments(ed),
        fills: mtext_preview_fills(ed),
        boxes: ed.glyph_boxes.clone(),
        sel: ed.sel,
        caret: ed.caret,
        caret_on: ed.caret_blink_on,
        minx: 0.0,
        miny: 0.0,
        scale: 1.0,
        content_h: size.1,
        ruler: ed.ruler.then(|| {
            let width = ed.frame_width() as f32;
            let growth = ed.box_growth();
            let left = if growth == 2.0 {
                -width * 0.5
            } else if growth < 0.0 {
                -width
            } else {
                0.0
            };
            BoxRuler {
                left,
                right: left + width,
                growth,
            }
        }),
        tabs: ed_tabs(ed),
        rotation: (angle.cos(), angle.sin()),
        cell: Some(cell),
        inplace: true,
        // A multileader owns additional graphics and cannot be hidden whole.
        translucent: ed.editing.is_none() || ed.hidden_source_tab.is_some(),
        marks: ed_marks(ed),
        fields: ed_fields(ed, field_display),
        highlight: ed_highlight(),
        background: crate::app::mtext_prefs::prefs().show_background,
    };
    let surface = crate::ui::ime_zone::ime_zone(
        iced::widget::canvas(prog).width(size.0).height(size.1),
        |v0| Message::CommandLine(CommandLineMsg::AppendChar(v0)),
    );
    let surface = with_editor_menus(ed, cell, angle, bottom_inset, toolbar_setting_on, surface);
    // Keep the commonly edited fields visible together on a normal viewport.
    // The first row still scrolls horizontally when the viewport is narrow.
    // The toolbar takes the width its controls need and scrolls sideways
    // only in a window narrower than that; this is the width it is kept
    // inside the window by.
    let toolbar_width = size.0.clamp(1.0, 1200.0);
    // With the ribbon's Text Editor tab on show (MTEXTTOOLBAR 2), the text
    // has no toolbar of its own; a panel the tab opens shows by the text.
    if !show_toolbar {
        let x = cell.corners.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
        let bottom = cell
            .corners
            .iter()
            .map(|p| p.y)
            .fold(f32::NEG_INFINITY, f32::max);
        let mut layers = stack![surface];
        if let Some(menu) = ed.menu {
            let anchor = iced::Point::new(
                x.clamp(0.0, (size.0 - 320.0).max(0.0)),
                (bottom + 8.0).clamp(0.0, (size.1 - 200.0).max(0.0)),
            );
            layers = layers.push(position_canvas_overlay(anchor, mtext_menu::panel(ed, menu)));
        }
        return layers.into();
    }
    let drag_handle = mouse_area(
        container(text("⋮⋮").size(15))
            .height(58)
            .center_y(58)
            .padding([2, 3]),
    )
    .on_press(Message::MText(MTextMsg::ToolbarGrab))
    .interaction(iced::mouse::Interaction::Grab);
    let toolbar = container(
        row![
            drag_handle,
            mtext_editor_content(
                ed,
                &styles,
                crate::ui::modal::ModalSizing::FILL,
                0.0,
                true,
                field_display,
            )
        ]
        .spacing(2),
    )
    .style(container::bordered_box)
    .padding(3);
    let x = cell
        .corners
        .iter()
        .map(|p| p.x)
        .fold(f32::INFINITY, f32::min);
    let y = cell
        .corners
        .iter()
        .map(|p| p.y)
        .fold(f32::INFINITY, f32::min);
    let bottom = cell
        .corners
        .iter()
        .map(|p| p.y)
        .fold(f32::NEG_INFINITY, f32::max);
    let toolbar_y = if y >= 95.0 {
        y - 95.0
    } else {
        bottom.min((size.1 - 95.0).max(0.0))
    };
    let anchor = iced::Point::new(
        (x + ed.toolbar_offset.x).clamp(0.0, (size.0 - toolbar_width).max(0.0)),
        (toolbar_y + ed.toolbar_offset.y).clamp(0.0, (size.1 - 100.0).max(0.0)),
    );
    // Laid out at its own width and kept inside the canvas: a toolbar wider
    // than the room right of the text moves left.
    mouse_area(stack![
        surface,
        position_canvas_overlay_clamped(anchor, 0.0, Vector::ZERO, toolbar.into())
    ])
    .on_move(|v0| Message::MText(MTextMsg::ToolbarMove(v0)))
    .on_release(Message::MText(MTextMsg::ToolbarRelease))
    .into()
}

pub(in crate::app) fn mtext_editor_overlay<'a>(
    ed: &'a MTextEditorState,
    styles: Vec<String>,
    modal_offset: iced::Vector,
    modal_resize: iced::Vector,
    modal_content_size: Option<iced::Size>,
    field_display: bool,
) -> Element<'a, Message> {
    let writing_area_px = modal_content_size
        .map(|size| size.width - 2.0 * MTEXT_PREVIEW_PAD)
        .unwrap_or(MTEXT_EDITOR_WRITING_WIDTH)
        .max(80.0);
    let measurement = mtext_editor_content(
        ed,
        &styles,
        crate::ui::modal::ModalSizing::INTRINSIC,
        (writing_area_px * 0.5).max(1.0),
        false,
        field_display,
    );
    let content = mtext_editor_content(
        ed,
        &styles,
        crate::ui::modal::ModalSizing::FILL,
        (writing_area_px * 0.5).max(1.0),
        false,
        field_display,
    );
    let content = crate::ui::modal::intrinsic_with_min(
        measurement,
        content,
        iced::Size::INFINITE,
        modal_resize,
        MTEXT_EDITOR_MIN_SIZE,
    );

    crate::ui::modal::modal(
        iced::widget::Space::new().width(Fill).height(Fill),
        t!("Text Editor"),
        content,
        Message::MText(MTextMsg::Ok),
        modal_offset,
        crate::ui::modal::ModalOptions::STANDARD,
    )
}

/// The right-click menu of a first-row field with a value of its own. One
/// `mouse_area` row: a button inside a `ContextMenu` overlay loses its press
/// state on every rebuild and never publishes (see `xref_manager::menu_row`).
fn reset_menu(field: &'static str, value: &str) -> Element<'static, Message> {
    let row = iced::widget::mouse_area(
        container(text(crate::tf!("Reset to style ({value})")).size(12)).padding([5, 12]),
    )
    .on_press(Message::MText(MTextMsg::ResetToStyle(field)))
    .interaction(iced::mouse::Interaction::Pointer);
    container(row)
        .style(container::bordered_box)
        .padding(2)
        .into()
}

/// A number box whose text reads as `kind`, with the red edge and the
/// reason while it does not read.
fn small_input(
    placeholder: &'static str,
    val: &str,
    kind: crate::entities::entry::EntryKind,
    on: fn(String) -> Message,
    w: f32,
) -> Element<'static, Message> {
    let input = text_input(placeholder, val)
        .on_input(on)
        .on_submit(Message::MText(MTextMsg::FieldSubmit))
        .width(iced::Length::Fixed(w))
        .padding(3)
        .size(12);
    crate::ui::style::panel_look::number_checked(input, val, kind, text_input::default)
}

/// A label above its control; font, height, width and oblique also say,
/// on a line of their own under the label, where their value comes from:
/// the style (green), the text's own (red), or the style with overrides
/// (orange).
fn labelled<'a>(
    toolbar_only: bool,
    name: std::borrow::Cow<'static, str>,
    origin: Option<ValueOrigin>,
    control: Element<'a, Message>,
) -> Element<'a, Message> {
    let mark: Element<'a, Message> = match origin {
        Some(origin) => {
            let (label, accent): (_, fn(&Theme) -> iced::Color) = match origin {
                ValueOrigin::Style => (crate::tr!("mtext-object-origin", "style"), |theme| {
                    theme.palette().success.base.color
                }),
                ValueOrigin::Custom => (crate::tr!("mtext-object-origin", "custom"), |theme| {
                    theme.palette().danger.base.color
                }),
                ValueOrigin::Mixed => (crate::tr!("mtext-object-origin", "mixed"), |theme| {
                    theme.palette().warning.base.color
                }),
            };
            text(label)
                .size(10)
                .font(iced::Font {
                    style: iced::font::Style::Italic,
                    ..iced::Font::DEFAULT
                })
                .style(move |theme: &Theme| {
                    // Readable on the editor's panel, lighter than the
                    // base in a dark theme and darker in a light one.
                    let background = theme.palette().background;
                    text::Style {
                        color: Some(crate::ui::style::common::readable_accent(
                            accent(theme),
                            background.weak.color,
                            background.base.text,
                        )),
                    }
                })
                .into()
        }
        None => iced::widget::Space::new().into(),
    };
    if toolbar_only {
        return row![
            column![text(name).size(10), container(mark).height(13)].spacing(0),
            control
        ]
        .spacing(3)
        .align_y(iced::Alignment::Center)
        .into();
    }
    // The mark keeps its line when there is none, and every control sits
    // in a band of one height: the labels, the marks and the controls
    // each share one line whatever the control's own height.
    let mark = container(mark).height(13);
    let control = container(control).height(30).center_y(30);
    iced::widget::column![text(name).size(11), mark, control]
        .spacing(0)
        .into()
}

/// A value of the text's own takes "Reset to style" on a right click.
fn resettable<'a>(
    ed: &'a MTextEditorState,
    field: &'static str,
    origin: Option<ValueOrigin>,
    cell: Element<'a, Message>,
) -> Element<'a, Message> {
    if origin != Some(ValueOrigin::Custom) {
        return cell;
    }
    let value = ed.style_value(field);
    iced_aw::ContextMenu::new(cell, move || reset_menu(field, &value)).into()
}

fn style_picker<'a>(
    ed: &'a MTextEditorState,
    styles: &[String],
    toolbar_only: bool,
) -> Element<'a, Message> {
    let mut style_opts: Vec<String> = if styles.is_empty() {
        vec!["Standard".to_string()]
    } else {
        styles.to_vec()
    };
    if !style_opts.contains(&ed.style) {
        style_opts.push(ed.style.clone());
    }
    crate::ui::dropdown_list::pick_list(Some(ed.style.clone()), style_opts, |value| {
        value.to_string()
    })
    .on_select(|v0| Message::MText(MTextMsg::Style(v0)))
    .text_size(11)
    .width(iced::Length::Fixed(if toolbar_only { 82.0 } else { 96.0 }))
    .into()
}

fn font_picker(
    ed: &MTextEditorState,
    toolbar_only: bool,
) -> Element<'_, Message> {
    // Without a font of its own the text draws with the style's, which the
    // field shows (the mark under the label says "By style").
    let font = ed.font_field();
    let selected = match &ed.object_style.font {
        Some(style_font) if font.trim().is_empty() => style_font.clone(),
        _ => crate::ui::font_picker::FontChoice::of_name(&font),
    };
    let file = match &selected {
        crate::ui::font_picker::FontChoice::Stroke(file) => file.clone(),
        _ => font,
    };
    crate::ui::font_picker::view(crate::ui::font_picker::FontPicker {
        state: &ed.font_picker,
        selected,
        file,
        width: iced::Length::Fixed(if toolbar_only { 120.0 } else { 150.0 }),
        read_only: false,
        on_event: |v0| Message::MText(MTextMsg::FontPicker(v0)),
    })
}

/// Same colour picker as the Properties panel (named swatches + "More…" full
/// palette), applied to the selection or the whole text.
fn color_picker(
    ed: &MTextEditorState,
    toolbar_only: bool,
) -> Element<'_, Message> {
    iced::widget::container(crate::ui::color_select::color_selector(
        ed.color_field(),
        ed.color_list_open == Some(crate::ui::messages::MTextColorList::Toolbar),
        crate::ui::color_select::ColorExtras {
            by_layer: true,
            by_block: false,
            ..Default::default()
        },
        |v0| Message::MText(MTextMsg::ColorChanged(v0)),
        Message::MText(MTextMsg::ColorPickerToggle(crate::ui::messages::MTextColorList::Toolbar)),
        Message::ColorWindow(ColorWindowMsg::OpenColorWindow(crate::app::ColorPickTarget::MText, ed.color_field())),
    ))
    .width(iced::Length::Fixed(if toolbar_only {
        110.0
    } else {
        150.0
    }))
    .into()
}

/// Row 1: the object's own values, each labelled.
fn object_row<'a>(
    ed: &'a MTextEditorState,
    styles: &[String],
    toolbar_only: bool,
    width: iced::Length,
) -> iced::widget::Row<'a, Message> {
    let annotative = checkbox(ed.annotative)
        .on_toggle(|v0| Message::MText(MTextMsg::Annotative(v0)))
        .size(14);
    let font_origin = Some(ed.value_origin("font"));
    let height_origin = ed.height_origin();
    let height_text = ed.height_field();
    let width_origin = Some(ed.value_origin("width"));
    let oblique_origin = Some(ed.value_origin("oblique"));
    row![
        labelled(
            toolbar_only,
            t!("Style"),
            None,
            row![style_picker(ed, styles, toolbar_only), mtext_menu::style_menu(ed)]
                .spacing(2)
                .align_y(iced::Alignment::Center)
                .into()
        ),
        resettable(
            ed,
            "font",
            font_origin,
            labelled(toolbar_only, t!("Font"), font_origin, font_picker(ed, toolbar_only))
        ),
        resettable(
            ed,
            "height",
            height_origin,
            labelled(
                toolbar_only,
                t!("Height"),
                height_origin,
                small_input(
                    "2.5",
                    ed.span_field("height", &height_text),
                    crate::entities::entry::LENGTH,
                    |v0| Message::MText(MTextMsg::Height(v0)),
                    64.0
                )
            )
        ),
        resettable(
            ed,
            "width",
            width_origin,
            labelled(
                toolbar_only,
                t!("Width factor"),
                width_origin,
                small_input(
                    "1",
                    ed.span_field("width", &ed.width),
                    crate::entities::entry::EntryKind::Scalar,
                    |v0| Message::MText(MTextMsg::Width(v0)),
                    64.0
                )
            )
        ),
        resettable(
            ed,
            "oblique",
            oblique_origin,
            labelled(
                toolbar_only,
                crate::tr!("mtext-object-origin", "oblique").into(),
                oblique_origin,
                row![
                    small_input(
                        "0",
                        ed.span_field("oblique", &ed.oblique),
                        crate::entities::entry::EntryKind::Angle,
                        |v0| Message::MText(MTextMsg::Oblique(v0)),
                        52.0
                    ),
                    text("°").size(12)
                ]
                .spacing(3)
                .align_y(iced::Alignment::Center)
                .into()
            )
        ),
        labelled(
            toolbar_only,
            t!("Rotation"),
            None,
            row![
                small_input(
                    "0",
                    &ed.rotation,
                    crate::entities::entry::EntryKind::Angle,
                    |v0| Message::MText(MTextMsg::Rotation(v0)),
                    52.0
                ),
                text("°").size(12)
            ]
            .spacing(3)
            .align_y(iced::Alignment::Center)
            .into()
        ),
        labelled(toolbar_only, t!("Color"), None, color_picker(ed, toolbar_only)),
        labelled(
            toolbar_only,
            "".into(),
            None,
            row![annotative, text(t!("Annotative")).size(11)]
                .spacing(3)
                .align_y(iced::Alignment::Center)
                .into()
        ),
    ]
    .spacing(if toolbar_only { 4 } else { 10 })
    .align_y(iced::Alignment::Start)
    .width(if toolbar_only {
        iced::Length::Shrink
    } else {
        width
    })
}

/// The bounds of the strokes and glyph boxes, turned with the text; empty
/// (the minimum above the maximum) without any.
fn preview_bounds(
    ed: &MTextEditorState,
    segments: &[PreviewStroke],
    rotation: (f32, f32),
) -> (f32, f32, f32, f32) {
    let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let mut extend = |x: f32, y: f32| {
        let (x, y) = turn(rotation, x, y);
        minx = minx.min(x);
        miny = miny.min(y);
        maxx = maxx.max(x);
        maxy = maxy.max(y);
    };
    for (seg, _, _) in segments {
        for &(x, y) in seg {
            extend(x, y);
        }
    }
    // Include glyph boxes so all-whitespace / box-only lines still anchor
    // the transform (hit-testing relies on minx/miny).
    for b in &ed.glyph_boxes {
        for (x, y) in [
            (b.xmin, b.ymin),
            (b.xmax, b.ymin),
            (b.xmax, b.ymax),
            (b.xmin, b.ymax),
        ] {
            extend(x, y);
        }
    }
    (minx, miny, maxx, maxy)
}

/// The ruler reads along the layout's x axis, so a turned preview has
/// none (the status bar's field still sets the width). The box grows
/// from its attachment: rightwards, both ways or leftwards.
fn preview_ruler(ed: &MTextEditorState) -> BoxRuler {
    let width = ed.frame_width() as f32;
    let growth = ed.box_growth();
    let (left, right) = if growth == 2.0 {
        (-width * 0.5, width * 0.5)
    } else if growth < 0.0 {
        (-width, 0.0)
    } else {
        (0.0, width)
    };
    BoxRuler {
        left,
        right,
        growth,
    }
}

/// Stands in for the preview while the window is measured.
fn preview_proxy(width: iced::Length, preview_height: iced::Length) -> Element<'static, Message> {
    // The preview is a flexible scroll viewport. Measuring its real canvas
    // would make long/wide MText dictate the dialog size, so the intrinsic
    // pass uses an empty viewport proxy. The toolbars alone determine its
    // width; the preview height follows that measured writing width.
    container(Space::new())
        .style(move |theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.base.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            }
        })
        .padding(2)
        .width(width)
        .height(preview_height)
        .into()
}

/// The rendered preview (the editor is preview-only), which scrolls in the
/// room the toolbars leave.
fn preview_area(
    ed: &MTextEditorState,
    width: iced::Length,
    preview_height: iced::Length,
    field_display: bool,
) -> Element<'_, Message> {
    let segments = mtext_preview_segments(ed);
    // The preview shows the text at the angle it will have in the drawing,
    // unless that is steeper than 45°: vertical or upside-down text is
    // laid out level, so it reads along the caret and the keyboard.
    let angle = ed.rotation_input_value().unwrap_or(0.0) as f32;
    let rotation = if angle == 0.0 || angle.cos() < std::f32::consts::FRAC_1_SQRT_2 {
        (1.0, 0.0)
    } else {
        (angle.cos(), angle.sin())
    };
    let (mut minx, mut miny, mut maxx, mut maxy) = preview_bounds(ed, &segments, rotation);
    let scale = ed.preview_scale();
    let ruler = (rotation == (1.0, 0.0)).then(|| preview_ruler(ed));
    if let Some(ruler) = ruler {
        if maxx < minx {
            (minx, maxx, miny, maxy) = (ruler.left, ruler.right, 0.0, 0.0);
        }
        minx = minx.min(ruler.left);
        maxx = maxx.max(ruler.right);
    }
    let band = ruler.map_or(0.0, |_| MTEXT_RULER_H);
    let content_h = band
        + if maxx >= minx {
            ((maxy - miny) * scale + 2.0 * MTEXT_PREVIEW_PAD).max(40.0)
        } else {
            40.0
        };
    // Multi-column MTEXT lays its columns out side by side, so the content
    // can be wider than the editor; size the canvas to the real content
    // width and let the scroll area pan horizontally to reach later columns.
    let content_w = if maxx >= minx {
        ((maxx - minx).max(ed.rect_width as f32) * scale + 2.0 * MTEXT_PREVIEW_PAD).max(40.0)
    } else {
        ed.rect_width as f32 * scale + 2.0 * MTEXT_PREVIEW_PAD
    };
    let prog = MTextPreview {
        segments,
        fills: mtext_preview_fills(ed),
        boxes: ed.glyph_boxes.clone(),
        sel: ed.sel,
        caret: ed.caret,
        caret_on: ed.caret_blink_on,
        minx,
        miny,
        scale,
        content_h,
        ruler,
        tabs: ed_tabs(ed),
        rotation,
        cell: None,
        inplace: false,
        translucent: false,
        marks: ed_marks(ed),
        fields: ed_fields(ed, field_display),
        highlight: ed_highlight(),
        background: false,
    };
    let cv = iced::widget::canvas(prog)
        .width(iced::Length::Fixed(content_w))
        .height(iced::Length::Fixed(content_h));
    // The preview fills the space the toolbars leave; it scrolls in BOTH
    // directions so a taller-than-view text scrolls vertically and a
    // wider-than-view multi-column text scrolls horizontally.
    use iced::widget::scrollable::{Direction, Scrollbar};
    // Typing into the preview goes through the platform input method, so
    // Chinese, Japanese and Korean text can be entered (#2231).
    let cv = crate::ui::ime_zone::ime_zone(cv, |v0| Message::CommandLine(CommandLineMsg::AppendChar(v0)));
    container(
        iced::widget::scrollable(cv)
            .direction(Direction::Both {
                vertical: Scrollbar::default(),
                horizontal: Scrollbar::default(),
            })
            .width(width)
            .height(preview_height),
    )
    .style(move |theme: &Theme| {
        let palette = theme.palette();
        container::Style {
            background: Some(Background::Color(palette.background.base.color)),
            border: Border {
                color: palette.background.neutral.color,
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        }
    })
    .padding(2)
    .id("mtext-editor-viewport")
    .width(width)
    .height(preview_height)
    .into()
}

fn mtext_editor_content<'a>(
    ed: &'a MTextEditorState,
    styles: &[String],
    sizing: crate::ui::modal::ModalSizing,
    intrinsic_preview_height: f32,
    toolbar_only: bool,
    field_display: bool,
) -> Element<'a, Message> {
    let width = sizing.width;
    let height = sizing.height;
    let preview_height = if matches!(height, iced::Length::Fill) {
        iced::Length::Fill
    } else {
        iced::Length::Fixed(intrinsic_preview_height)
    };
    // ── Row 1: the object's own values, each labelled ──────────────────────
    let row1 = object_row(ed, styles, toolbar_only, width);

    // ── Row 2: character formatting, undo, alignment and the menus ─────────
    // Below its full width the row scrolls sideways; the thin bar sits
    // under the controls, never over them.
    // The floating toolbar is as wide as its controls (#5070): its rows
    // scroll only when the window is narrower than that.
    let row_width = if toolbar_only {
        iced::Length::Shrink
    } else {
        width
    };
    let row2 = iced::widget::scrollable(mtext_toolbar::format_row(ed))
        .id("mtext-toolbar-2")
        .direction(iced::widget::scrollable::Direction::Horizontal(
            iced::widget::scrollable::Scrollbar::new()
                .width(4)
                .scroller_width(4)
                .spacing(2),
        ))
        .width(row_width);

    if toolbar_only {
        let fields = scrollable(row1)
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(3)
                    .scroller_width(3),
            ))
            .width(row_width);
        return column![
            fields,
            row![row2, mtext_toolbar::compact_status_bar(ed)]
                .spacing(3)
                .align_y(iced::Alignment::Center)
        ]
        .spacing(2)
        .into();
    }

    // ── Body: the rendered preview (the editor is preview-only). It fills the
    // space left by the toolbars, so the resizable modal's extra height flows
    // into the text area. ─────────────────────────────────────────────────
    let body: Element<'a, Message> = if !matches!(height, iced::Length::Fill) {
        preview_proxy(width, preview_height)
    } else {
        preview_area(ed, width, preview_height, field_display)
    };

    container(
        column![row1, row2, body, mtext_toolbar::status_bar(ed, width)]
            .spacing(6)
            .width(width)
            .height(height),
    )
    .width(width)
    .height(height)
    .into()
}

#[cfg(test)]
mod cell_editor_wheel_tests {
    use crate::ui::messages::ViewportMsg;
    use super::*;
    #[test]
    fn wheel_over_the_typed_in_cell_still_zooms_the_drawing() {
        wheel_zooms_over_editor(false);
    }

    #[test]
    fn wheel_over_the_inplace_text_editor_still_zooms_the_drawing() {
        wheel_zooms_over_editor(true);
    }

    fn wheel_zooms_over_editor(inplace: bool) {
        let p = |x, y| iced::Point::new(x, y);
        let cell = crate::app::table_cell_edit::CellCanvas {
            origin: p(100.0, 100.0),
            x: iced::Vector::new(1.0, 0.0),
            y: iced::Vector::new(0.0, 1.0),
            corners: [
                p(100.0, 100.0),
                p(300.0, 100.0),
                p(300.0, 160.0),
                p(100.0, 160.0),
            ],
            height: 60.0,
            fill: None,
        };
        let editor = MTextPreview {
            segments: Vec::new(),
            fills: Vec::new(),
            boxes: Vec::new(),
            sel: None,
            caret: 0,
            caret_on: true,
            minx: 0.0,
            miny: 0.0,
            scale: 1.0,
            content_h: 600.0,
            ruler: None,
            tabs: Vec::new(),
            rotation: (1.0, 0.0),
            cell: Some(cell),
            inplace,
            translucent: false,
            marks: Vec::new(),
            fields: Vec::new(),
            highlight: None,
            background: false,
        };
        let drawing =
            mouse_area(Space::new().width(Fill).height(Fill)).on_scroll(|v0| Message::Viewport(ViewportMsg::Scroll(v0)));
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            iced::Size::new(800.0, 600.0),
            stack![
                drawing,
                iced::widget::canvas(editor).width(Fill).height(Fill)
            ],
        );
        ui.point_at(p(200.0, 130.0));
        ui.simulate([Event::Mouse(iced::mouse::Event::WheelScrolled {
            delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
        })]);
        assert!(ui
            .into_messages()
            .any(|m| matches!(m, Message::Viewport(ViewportMsg::Scroll(_)))));
    }
}
