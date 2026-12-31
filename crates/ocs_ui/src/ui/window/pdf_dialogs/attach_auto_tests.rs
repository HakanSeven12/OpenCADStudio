use super::*;

fn click_text(state: &PdfAttachState, label: &'static str) -> Vec<Message> {
    let _lock = crate::ui::headless_ui_lock();
    let mut ui = iced_test::simulator::Simulator::with_size(
        iced::Settings::default(),
        (1100.0, 700.0),
        view_attach(state, crate::ui::modal::ModalSizing::FILL),
    );
    ui.click(label).expect("dialog control is drawn");
    ui.into_messages().collect()
}

#[test]
fn automatic_checkbox_toggles_only_when_geopdf_is_available() {
    let mut state = PdfAttachState::new(Vec::new());
    state.geopdf_available = true;
    state.geopdf_auto = true;
    let messages = click_text(&state, "Place automatically (GeoPDF)");
    assert!(messages.iter().any(|message| matches!(
        message,
        Message::PdfDialog(PdfDialogMsg::AttachGeoPdfAuto(false))
    )));

    state.geopdf_auto = false;
    let messages = click_text(&state, "Place automatically (GeoPDF)");
    assert!(messages.iter().any(|message| matches!(
        message,
        Message::PdfDialog(PdfDialogMsg::AttachGeoPdfAuto(true))
    )));

    state.geopdf_available = false;
    let messages = click_text(&state, "Place automatically (GeoPDF)");
    assert!(!messages.iter().any(|message| matches!(
        message,
        Message::PdfDialog(PdfDialogMsg::AttachGeoPdfAuto(_))
    )));
}

#[test]
fn automatic_mode_disables_manual_on_screen_controls() {
    let mut state = PdfAttachState::new(Vec::new());
    state.geopdf_available = true;
    state.geopdf_auto = true;
    state.insert_on_screen = true;
    let messages = click_text(&state, "On screen");
    assert!(!messages.iter().any(|message| matches!(
        message,
        Message::PdfDialog(PdfDialogMsg::AttachInsertOnScreen(_))
    )));

    state.geopdf_auto = false;
    let messages = click_text(&state, "On screen");
    assert!(messages.iter().any(|message| matches!(
        message,
        Message::PdfDialog(PdfDialogMsg::AttachInsertOnScreen(false))
    )));
}
#[test]
fn preview_dpi_gives_the_long_side_in_pixels() {
    // A 10 x 5 inch page at 160 dpi is 1600 px on its long side.
    assert_eq!(long_side_dpi(PREVIEW_LONG_SIDE_PX, 10.0, 5.0), 160.0);
    assert_eq!(long_side_dpi(PREVIEW_LONG_SIDE_PX, 5.0, 10.0), 160.0);
    assert_eq!(long_side_dpi(THUMB_LONG_SIDE_PX, 11.0, 8.5), 20.0);
    // A page of no size does not divide by zero.
    assert!(long_side_dpi(PREVIEW_LONG_SIDE_PX, 0.0, 0.0).is_finite());
}

fn pixel() -> image::Handle {
    image::Handle::from_rgba(1, 1, vec![0, 0, 0, 255])
}

#[test]
fn a_page_is_rendered_once_and_a_late_result_is_dropped() {
    let mut sharp = SharpPreviews::new("a.pdf");
    assert!(sharp.want(0));
    assert!(!sharp.want(0), "asked for once");
    // Ready for the chosen page: kept.
    assert!(sharp.accept("a.pdf", 0, 0, Some(pixel())));
    assert!(sharp.get(0).is_some());
    assert!(!sharp.want(0), "cached, not rendered again");

    // The user moved on before page 1 finished: dropped, and page 1 can
    // be asked for again.
    assert!(sharp.want(1));
    assert!(!sharp.accept("a.pdf", 1, 0, Some(pixel())));
    assert!(sharp.get(1).is_none());
    assert!(sharp.want(1));

    // A result of another file is dropped and leaves the cache alone.
    assert!(!sharp.accept("b.pdf", 0, 0, Some(pixel())));
    assert!(sharp.get(0).is_some());
    assert!(!sharp.want(1), "page 1 is being rendered");

    // A page that cannot be drawn is not tried again.
    assert!(sharp.want(2));
    assert!(sharp.accept("a.pdf", 2, 2, None));
    assert!(sharp.get(2).is_none());
    assert!(!sharp.want(2));
}

fn import_state(selected: usize, sharp: SharpPreviews) -> PdfImportFileState {
    PdfImportFileState {
        path: "a.pdf".into(),
        pages: (0..2)
            .map(|n| PageThumb {
                label: (n + 1).to_string(),
                image: Some(pixel()),
            })
            .collect(),
        page_sizes: vec!["100 x 100 mm".into(); 2],
        selected,
        sharp,
        page_text: (selected + 1).to_string(),
        insert_on_screen: false,
        scale: "1".into(),
        rotation: RotationChoice::ALL[0],
        page_size: String::new(),
        settings: crate::modules::insert::pdf_import::import_settings(),
    }
}

/// Whether the drawn window shows the placeholder text.
fn shows_placeholder(state: &PdfImportFileState) -> bool {
    let _lock = crate::ui::headless_ui_lock();
    let mut ui = iced_test::simulator::Simulator::with_size(
        iced::Settings::default(),
        (1100.0, 700.0),
        view_import_file(state, crate::ui::modal::ModalSizing::FILL),
    );
    ui.find("Rendering preview...").is_ok()
}

#[test]
fn a_page_without_a_sharp_image_shows_the_placeholder_not_the_thumbnail() {
    let mut sharp = SharpPreviews::new("a.pdf");
    assert!(sharp.want(0));
    // The thumbnail of page 0 exists, but is never the large preview.
    let state = import_state(0, sharp);
    assert!(state.pages[0].image.is_some());
    assert!(preview_image(&state).is_none());
    assert!(shows_placeholder(&state));
}

#[test]
fn a_page_with_its_sharp_image_shows_it() {
    let mut sharp = SharpPreviews::new("a.pdf");
    assert!(sharp.want(1));
    assert!(sharp.accept("a.pdf", 1, 1, Some(pixel())));
    let state = import_state(1, sharp);
    assert!(preview_image(&state).is_some());
    assert!(!shows_placeholder(&state));
}

#[test]
fn the_placeholder_follows_the_chosen_page() {
    // Page 0 is sharp; page 1 is chosen and has no sharp image yet.
    let mut sharp = SharpPreviews::new("a.pdf");
    assert!(sharp.want(0));
    assert!(sharp.accept("a.pdf", 0, 0, Some(pixel())));
    let state = import_state(1, sharp);
    assert!(preview_image(&state).is_none());
    assert!(shows_placeholder(&state));
}
