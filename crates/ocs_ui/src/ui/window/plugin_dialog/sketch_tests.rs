//! API v64: a plugin's small drawing.

use super::sketch::{mark_path, sketch_view};
use super::*;
use crate::ui::dock::Chrome;
use crate::ui::window::plugin_panel::PluginPanelState;
use iced_test::simulator::Simulator;
use ocs_plugin_api::dialog::{PanelDef, PanelStyle, SketchItem};

fn line(x: f32) -> SketchItem {
    SketchItem::Line {
        from: [x, 0.0],
        to: [40.0, 20.0],
        color: None,
    }
}

fn riser() -> DialogControl {
    DialogControl::Sketch {
        id: "riser".to_string(),
        width: 120.0,
        height: 80.0,
        items: vec![
            line(0.0),
            SketchItem::Arc {
                center: [60.0, 40.0],
                radius: 10.0,
                start: 0.0,
                end: 90.0,
                color: Some([255, 0, 0]),
            },
            SketchItem::Text {
                at: [2.0, 2.0],
                text: "DN25".to_string(),
                size: 12.0,
                color: None,
            },
        ],
    }
}

/// The columns of a `room` wide panel in which a sketch 300 wide with a red
/// line near its right side shows red.
fn red_columns(room: f32) -> Vec<usize> {
    use iced_test::core::renderer::{Headless, Settings, Style};
    use iced_test::runtime::user_interface::{Cache, UserInterface};

    let _guard = crate::ui::headless_ui_lock();
    let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(Settings::default(), Some("tiny-skia")))
        .expect("headless renderer");
    let items = [SketchItem::Line { from: [280.0, 0.0], to: [280.0, 80.0], color: Some([255, 0, 0]) }];
    let size = iced::Size::new(room, 80.0);
    let mut ui = UserInterface::build(sketch_view(&items, 300.0, 80.0), size, Cache::default(), &mut renderer);
    let style = Style { text_color: iced::Color::BLACK };
    ui.draw(&mut renderer, &iced::Theme::Light, &style, iced::mouse::Cursor::Unavailable);
    let pixels = renderer.screenshot(iced::Size::new(room as u32, 80), 1.0, iced::Color::WHITE);
    let row = &pixels[..room as usize * 4];
    (0..room as usize).filter(|x| row[x * 4] > 200 && row[x * 4 + 1] < 180).collect()
}

#[test]
fn a_sketch_draws_smaller_in_a_narrower_panel_and_never_larger() {
    for (room, at) in [(150.0, 140), (300.0, 280), (600.0, 280)] {
        let columns = red_columns(room);
        assert!(!columns.is_empty(), "{room}: the right side is cut");
        assert!(columns.iter().all(|x| x.abs_diff(at) <= 2), "{room}: {columns:?}");
    }
}

/// Every line-work mark with numbers for coordinates draws; a mark with
/// one that is no number is skipped, and text is no path.
#[test]
fn marks_draw_unless_a_coordinate_is_no_number() {
    assert!(mark_path(&line(0.0)).is_some());
    assert!(mark_path(&line(f32::NAN)).is_none());
    let arc = |radius: f32| SketchItem::Arc {
        center: [0.0, 0.0],
        radius,
        start: 350.0,
        end: 10.0,
        color: None,
    };
    assert!(mark_path(&arc(5.0)).is_some());
    assert!(mark_path(&arc(0.0)).is_none());
    let polyline = |points: Vec<[f32; 2]>| SketchItem::Polyline {
        points,
        closed: true,
        color: None,
    };
    assert!(mark_path(&polyline(vec![[0.0, 0.0], [5.0, 5.0]])).is_some());
    assert!(mark_path(&polyline(Vec::new())).is_none());
    let text = SketchItem::Text {
        at: [0.0, 0.0],
        text: "A".to_string(),
        size: 10.0,
        color: None,
    };
    assert!(mark_path(&text).is_none());
}

/// A dialog draws its sketch, which is no form value; a plugin's drawing
/// replaces the definition's and stays out of the text values.
#[test]
fn a_dialog_sketch_is_display_and_takes_new_drawings() {
    let mut state = PluginDialogState::new(DialogDef::new("Riser").with_control(riser()));
    let _ = Simulator::with_size(iced::Settings::default(), (400.0, 300.0), state.view());
    assert!(state.collect_response_map().is_empty());
    state.update_values(HashMap::from([(
        "riser".to_string(),
        DialogValue::Sketch(vec![line(5.0)]),
    )]));
    assert_eq!(state.sketches.get("riser"), Some(&vec![line(5.0)]));
    assert!(!state.text_values.contains_key("riser"));
    let _ = Simulator::with_size(iced::Settings::default(), (400.0, 300.0), state.view());
}

/// A panel, in both styles, draws its sketch; the snapshot knows the
/// control and carries no value for it.
#[test]
fn a_panel_sketch_is_display_and_takes_new_drawings() {
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let def = PanelDef::new("riser", "Riser")
            .with_style(style)
            .with_control(riser());
        let mut state = PluginPanelState::from_def(def);
        let _ = Simulator::with_size(
            iced::Settings::default(),
            (400.0, 300.0),
            state.view(1, 320.0, Chrome::default()),
        );
        state.update_values(HashMap::from([(
            "riser".to_string(),
            DialogValue::Sketch(vec![line(5.0)]),
        )]));
        assert_eq!(
            state.sketches.get("riser"),
            Some(&vec![line(5.0)]),
            "{style:?}"
        );
        let snapshot = state.snapshot(1);
        assert!(
            snapshot.errors.is_empty(),
            "{style:?}: {:?}",
            snapshot.errors
        );
        assert!(!snapshot.values.contains_key("riser"), "{style:?}");
    }
}
