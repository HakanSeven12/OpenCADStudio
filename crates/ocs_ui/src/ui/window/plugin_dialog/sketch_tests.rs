//! API v64: a plugin's small drawing.

use super::sketch::mark_path;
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
