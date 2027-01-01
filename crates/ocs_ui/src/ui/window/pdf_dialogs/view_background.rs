//! The background of a view (-VIEW sEttings Background).

use super::*;
use super::cloud_color_map::swatch;
use iced::widget::column;

/// What a named view shows behind the drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BgKind {
    None,
    Solid,
    Gradient,
    Image,
}

/// Where an image background sits: centred, stretched over the view, or
/// repeated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BgPosition {
    Center,
    Stretch,
    Tile,
}

impl BgPosition {
    pub const ALL: [BgPosition; 3] = [BgPosition::Center, BgPosition::Stretch, BgPosition::Tile];
}

impl fmt::Display for BgPosition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&match self {
            BgPosition::Center => crate::tr!("view-background", "center"),
            BgPosition::Stretch => crate::tr!("view-background", "stretch"),
            BgPosition::Tile => crate::tr!("view-background", "tile"),
        })
    }
}

/// A background image as the preview draws it.
pub struct BgPreview {
    pub size: [u32; 2],
    /// Unmirrored, mirrored in x, in y, in both.
    pub handles: [image::Handle; 4],
}

/// Whether the background image is a file that the app may open. The path can
/// come from the drawing.
pub fn bg_image_exists(path: &str) -> bool {
    let path = path.trim();
    ocs_base::servers::allowed(path) && std::path::Path::new(path).is_file()
}

/// Loads a background image for the preview, at most 512 pixels a side.
pub fn bg_preview(path: &str) -> Option<BgPreview> {
    if !bg_image_exists(path) {
        return None;
    }
    let decoded = ::image::open(path.trim()).ok()?;
    let size = [decoded.width(), decoded.height()];
    let small = if size[0].max(size[1]) > 512 {
        decoded.thumbnail(512, 512)
    } else {
        decoded
    }
    .to_rgba8();
    let handle = |pixels: ::image::RgbaImage| {
        image::Handle::from_rgba(pixels.width(), pixels.height(), pixels.into_raw())
    };
    let flip_x = ::image::imageops::flip_horizontal(&small);
    let flip_y = ::image::imageops::flip_vertical(&small);
    let flip_xy = ::image::imageops::flip_vertical(&flip_x);
    Some(BgPreview {
        size,
        handles: [
            handle(small),
            handle(flip_x),
            handle(flip_y),
            handle(flip_xy),
        ],
    })
}

/// Image offsets the reference's Adjust Image sliders reach, in pixels.
pub const BG_OFFSET_LIMIT: f64 = 2000.0;
/// Image scales the reference's sliders reach (slider value / 10).
pub const BG_SCALE_LIMIT: f64 = 10.0;

/// One spinner step on an image background field: a pixel for an offset, a
/// tenth for a scale, which skips 0 (the reference ignores a zero scale).
pub fn bg_step(field: u8, value: f64, dir: i8) -> f64 {
    let dir = f64::from(dir.signum());
    if field < 2 {
        return (value.round() + dir).clamp(-BG_OFFSET_LIMIT, BG_OFFSET_LIMIT);
    }
    let mut next = ((value * 10.0).round() + dir) / 10.0;
    if next.abs() < 0.05 {
        next += dir / 10.0;
    }
    next.clamp(-BG_SCALE_LIMIT, BG_SCALE_LIMIT)
}

/// The Background dialog's fields for one named view.
pub struct ViewBackgroundState {
    pub view: String,
    pub kind: BgKind,
    pub solid: [u8; 3],
    pub top: [u8; 3],
    pub middle: [u8; 3],
    pub bottom: [u8; 3],
    pub three: bool,
    pub rotation: String,
    pub image: String,
    pub position: BgPosition,
    pub aspect: bool,
    /// The image's offset (pixels) and scale as typed, and the scale the
    /// view's image had (kept for a zero scale).
    pub offset: [String; 2],
    pub scale: [String; 2],
    pub scale_base: [f64; 2],
    /// The chosen image for the preview: its size in pixels and a small copy
    /// as it is and mirrored (x, y, both), for negative scales.
    pub preview: Option<BgPreview>,
    /// The drawing viewport's size, which the preview stands for.
    pub viewport: [f32; 2],
    /// The drawing area colour, shown for no background.
    pub canvas: [u8; 3],
}

pub fn view_background<'a>(
    state: &'a ViewBackgroundState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let kind = segmented(
        vec![
            (BgKind::None, crate::tr!("view-background", "none")),
            (BgKind::Solid, crate::tr!("view-background", "solid")),
            (BgKind::Gradient, crate::tr!("view-background", "gradient")),
            (BgKind::Image, crate::tr!("view-background", "image")),
        ],
        state.kind,
        PdfDialogMsg::BgKind,
    );
    let preview: Element<'a, Message> = match state.kind {
        BgKind::None => container(bg_note(crate::tr!("view-background", "canvas")))
            .center(Fill)
            .style(bg_frame(Background::Color(bg_rgb(state.canvas))))
            .into(),
        BgKind::Solid => container(Space::new())
            .width(Fill)
            .height(Fill)
            .style(bg_frame(Background::Color(bg_rgb(state.solid))))
            .into(),
        BgKind::Gradient => {
            // Bottom colour at the start, top at the end, turned
            // counter-clockwise by the rotation.
            let angle = state.rotation.trim().parse::<f32>().unwrap_or(0.0);
            let mut linear = iced::gradient::Linear::new(iced::Radians(-angle.to_radians()))
                .add_stop(0.0, bg_rgb(state.bottom));
            if state.three {
                linear = linear.add_stop(0.5, bg_rgb(state.middle));
            }
            linear = linear.add_stop(1.0, bg_rgb(state.top));
            container(Space::new())
                .width(Fill)
                .height(Fill)
                .style(bg_frame(Background::Gradient(iced::Gradient::Linear(linear))))
                .into()
        }
        BgKind::Image => bg_image_preview(state),
    };
    let preview = card(
        crate::tr!("view-background", "preview"),
        container(preview).width(Fill).height(Length::Fixed(150.0)),
    );
    let options = bg_options(state);
    let adjust = (state.kind == BgKind::Image).then(|| adjust_card(state));
    let mut body = column![kind, preview, options].spacing(10);
    if let Some(adjust) = adjust {
        body = body.push(adjust);
    }
    column![
        body,
        footer(
            "background",
            None,
            crate::tr!("view-background", "apply").into(),
            PdfDialogMsg::BgApply
        ),
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

fn bg_rgb(c: [u8; 3]) -> iced::Color {
    iced::Color::from_rgb8(c[0], c[1], c[2])
}

/// The framed fill of the background preview.
fn bg_frame(background: Background) -> impl Fn(&Theme) -> container::Style {
    move |_: &Theme| container::Style {
        background: Some(background),
        border: Border {
            width: 1.0,
            radius: 4.0.into(),
            color: iced::Color::from_rgb8(0x4a, 0x4a, 0x4a),
        },
        ..Default::default()
    }
}

fn bg_note(label: String) -> iced::widget::Text<'static> {
    text(label).size(11).style(muted_style)
}

fn bg_image_preview(state: &ViewBackgroundState) -> Element<'_, Message> {
    if bg_image_exists(&state.image) {
        let canvas = Background::Color(bg_rgb(state.canvas));
        if state.position == BgPosition::Stretch {
            // Filling the view; keeping the aspect ratio it covers
            // the view and the overflow is cut off.
            let fit = if state.aspect {
                iced::ContentFit::Cover
            } else {
                iced::ContentFit::Fill
            };
            let handle = state.preview.as_ref().map_or_else(
                || image::Handle::from_path(state.image.trim()),
                |preview| preview.handles[0].clone(),
            );
            container(image(handle).content_fit(fit).width(Fill).height(Fill))
                .center(Fill)
                .clip(true)
                .style(bg_frame(canvas))
                .into()
        } else {
            // The image at its size times its scale, moved by its
            // offset, in a view of the drawing viewport's shape.
            let parse = |v: &String, d: f64| {
                v.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .unwrap_or(d)
            };
            let offset = [parse(&state.offset[0], 0.0), parse(&state.offset[1], 0.0)];
            let scale = [0, 1].map(|k| {
                let v = parse(&state.scale[k], state.scale_base[k]);
                if v.abs() < 1e-9 {
                    state.scale_base[k]
                } else {
                    v
                }
            });
            let [iw, ih] = state
                .preview
                .as_ref()
                .map_or([1, 1], |preview| preview.size);
            // A negative scale mirrors the image.
            let mirrored = usize::from(scale[0] < 0.0) | usize::from(scale[1] < 0.0) << 1;
            let handle = state.preview.as_ref().map_or_else(
                || image::Handle::from_path(state.image.trim()),
                |preview| preview.handles[mirrored].clone(),
            );
            let viewport = state.viewport;
            // The image's pixels and offsets are device pixels; the
            // viewport is measured in logical ones.
            let device = crate::scene::view::device_scale().max(0.1);
            let tile = state.position == BgPosition::Tile;
            container(iced::widget::responsive(move |size| {
                let factor = size.height / viewport[1].max(1.0) / device;
                let w = (iw as f32 * scale[0].abs() as f32 * factor).max(1.0);
                let h = (ih as f32 * scale[1].abs() as f32 * factor).max(1.0);
                let x = size.width / 2.0 + offset[0] as f32 * factor - w / 2.0;
                let y = size.height / 2.0 + offset[1] as f32 * factor - h / 2.0;
                let (cols, rows) = if tile {
                    (
                        (size.width / w).ceil() as i32 + 1,
                        (size.height / h).ceil() as i32 + 1,
                    )
                } else {
                    (0, 0)
                };
                let mut layers = iced::widget::Stack::new()
                    .width(Fill)
                    .height(Fill)
                    .push(container(Space::new()).width(Fill).height(Fill));
                let x0 = if tile { x - (x / w).ceil() * w } else { x };
                let y0 = if tile { y - (y / h).ceil() * h } else { y };
                for row_index in 0..=rows.min(60) {
                    for col_index in 0..=cols.min(60) {
                        let at = iced::Point::new(
                            x0 + col_index as f32 * w,
                            y0 + row_index as f32 * h,
                        );
                        layers = layers.push(
                            iced::widget::pin(
                                image(handle.clone())
                                    .content_fit(iced::ContentFit::Fill)
                                    .width(Length::Fixed(w))
                                    .height(Length::Fixed(h)),
                            )
                            .position(at),
                        );
                    }
                }
                Element::<Message>::from(layers)
            }))
            .width(Fill)
            .height(Fill)
            .clip(true)
            .style(bg_frame(canvas))
            .into()
        }
    } else {
        container(bg_note(crate::tr!("view-background", "no-image")))
            .center(Fill)
            .style(bg_frame(Background::Color(iced::Color::from_rgb8(
                0x1a, 0x1a, 0x1a,
            ))))
            .into()
    }
}

/// The settings of the picked kind of background.
fn bg_options<'a>(state: &'a ViewBackgroundState) -> Element<'a, Message> {
    let label = |value: String, enabled: bool| {
        text(value)
            .size(11)
            .style(move |theme: &Theme| {
                if enabled {
                    muted_style(theme)
                } else {
                    text::Style {
                        color: Some(theme.palette().background.strong.color),
                    }
                }
            })
            .width(Length::Fixed(92.0))
    };
    let color_row =
        |name: String, slot: u8, color: [u8; 3], enabled: bool| -> Element<'a, Message> {
            let mut pick = button(text(crate::tr!("view-background", "select")).size(11))
                .style(button_style(false))
                .padding([4, 10]);
            if enabled {
                pick = pick.on_press(msg(PdfDialogMsg::BgPickColor(slot)));
            }
            row![
                label(name, enabled),
                swatch(color, 64.0, 22.0),
                text(format!("{},{},{}", color[0], color[1], color[2]))
                    .size(11)
                    .style(muted_style),
                Space::new().width(Fill),
                pick,
            ]
            .spacing(8)
            .align_y(iced::Center)
            .into()
        };
    match state.kind {
        BgKind::None => card(
            crate::tr!("view-background", "info"),
            bg_note(crate::tr!("view-background", "none-info")),
        ),
        BgKind::Solid => card(
            crate::tr!("view-background", "solid-color"),
            color_row(crate::tr!("view-background", "color"), 0, state.solid, true),
        ),
        BgKind::Gradient => card(
            crate::tr!("view-background", "gradient"),
            column![
                row![
                    chip(
                        crate::tr!("view-background", "three-colors"),
                        state.three,
                        msg(PdfDialogMsg::BgThree(!state.three))
                    ),
                    Space::new().width(Fill),
                    text(crate::tr!("view-background", "rotation"))
                        .size(11)
                        .style(muted_style),
                    text_input("", &state.rotation)
                        .on_input(|v| msg(PdfDialogMsg::BgRotation(v)))
                        .size(11)
                        .padding([4, 8])
                        .width(Length::Fixed(64.0))
                        .style(field_style),
                ]
                .spacing(8)
                .align_y(iced::Center),
                color_row(crate::tr!("view-background", "top"), 1, state.top, true),
                color_row(
                    crate::tr!("view-background", "middle"),
                    2,
                    state.middle,
                    state.three
                ),
                color_row(
                    crate::tr!("view-background", "bottom"),
                    3,
                    state.bottom,
                    true
                ),
            ]
            .spacing(8),
        ),
        BgKind::Image => card(
            crate::tr!("view-background", "image"),
            column![
                row![
                    text_input("", &state.image)
                        .on_input(|v| msg(PdfDialogMsg::BgImage(v)))
                        .size(11)
                        .padding([4, 8])
                        .width(Fill)
                        .style(field_style),
                    button(text(crate::tr!("view-background", "browse")).size(11))
                        .on_press(msg(PdfDialogMsg::BgBrowse))
                        .style(button_style(false))
                        .padding([4, 10]),
                ]
                .spacing(8)
                .align_y(iced::Center),
                row![
                    label(crate::tr!("view-background", "position"), true),
                    pick_list(
                        Some(state.position),
                        BgPosition::ALL.to_vec(),
                        |p: &BgPosition| { p.to_string() }
                    )
                    .on_select(|p| msg(PdfDialogMsg::BgPosition(p)))
                    .text_size(12)
                    .padding([4, 8])
                    .width(Fill),
                ]
                .spacing(8)
                .align_y(iced::Center),
                chip(
                    crate::tr!("view-background", "aspect"),
                    state.aspect,
                    msg(PdfDialogMsg::BgAspect(!state.aspect))
                ),
            ]
            .spacing(8),
        ),
    }
}

/// The image's offset and scale (the reference's Adjust Image): pixel offsets
/// and scales with spinners and a reset; inactive while the image is
/// stretched over the view, where the reference ignores them.
fn adjust_card<'a>(state: &'a ViewBackgroundState) -> Element<'a, Message> {
    let enabled = state.position != BgPosition::Stretch;
    let dim = move |theme: &Theme| {
        if enabled {
            muted_style(theme)
        } else {
            text::Style {
                color: Some(theme.palette().background.strong.color),
            }
        }
    };
    let spin = |field: u8| -> Element<'a, Message> {
        let value = if field < 2 {
            &state.offset[field as usize]
        } else {
            &state.scale[field as usize - 2]
        };
        let mut input = text_input("", value)
            .size(11)
            .padding([4, 8])
            .width(Length::Fixed(64.0))
            .style(move |theme: &Theme, status| {
                let mut style = field_style(theme, status);
                if !enabled {
                    style.value = theme.palette().background.strong.color;
                }
                style
            });
        if enabled {
            input = input.on_input(move |v| {
                if field < 2 {
                    let mut pair = state.offset.clone();
                    pair[field as usize] = v;
                    msg(PdfDialogMsg::BgOffset(pair))
                } else {
                    let mut pair = state.scale.clone();
                    pair[field as usize - 2] = v;
                    msg(PdfDialogMsg::BgScale(pair))
                }
            });
        }
        let arrow = |up: bool| {
            let mut b = button(crate::ui::icons::themed_arrow_toggle(up, 7.0))
                .style(button_style(false))
                .padding([1, 4]);
            if enabled {
                b = b.on_press(msg(PdfDialogMsg::BgStep(field, if up { 1 } else { -1 })));
            }
            b
        };
        row![input, column![arrow(true), arrow(false)].spacing(1)]
            .spacing(2)
            .align_y(iced::Center)
            .into()
    };
    let axis = |name: &'static str| text(name).size(11).style(dim);
    let line = |label: String, a: u8, b: u8, unit: bool| -> Element<'a, Message> {
        let mut r = row![
            text(label).size(11).style(dim).width(Length::Fixed(72.0)),
            axis("X"),
            spin(a),
            axis("Y"),
            spin(b),
        ]
        .spacing(6)
        .align_y(iced::Center);
        if unit {
            r = r.push(
                text(crate::tr!("view-background", "pixels"))
                    .size(11)
                    .style(dim),
            );
        }
        r.into()
    };
    let mut reset = button(text(crate::tr!("view-background", "reset")).size(11))
        .style(button_style(false))
        .padding([3, 10]);
    if enabled {
        reset = reset.on_press(msg(PdfDialogMsg::BgReset));
    }
    container(
        column![
            row![
                text(crate::tr!("view-background", "adjust").to_uppercase())
                    .size(10)
                    .style(move |theme: &Theme| {
                        if enabled {
                            accent_text(theme)
                        } else {
                            dim(theme)
                        }
                    }),
                Space::new().width(Fill),
                reset,
            ]
            .align_y(iced::Center),
            line(crate::tr!("view-background", "offset"), 0, 1, true),
            line(crate::tr!("view-background", "scale"), 2, 3, false),
        ]
        .spacing(8),
    )
    .padding([10, 12])
    .width(Fill)
    .style(card_style)
    .into()
}
