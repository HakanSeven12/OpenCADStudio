use iced::{Point, Rectangle};
use iced_test::simulator;

use super::map::{Seen, Sides, lonlat, world};
use super::*;
use ocs_plugin_api::dialog::{LonLat, MapTile, MapTileId, MapUpdate, MapView};

const BOX: Rectangle = Rectangle { x: 20.0, y: 10.0, width: 640.0, height: 480.0 };
const TOWN: LonLat = [4.6606, 51.8142];

fn near(a: LonLat, b: LonLat) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

/// The tile a web map shows for a place (OpenStreetMap's own example).
#[test]
fn a_place_falls_in_the_tile_of_the_usual_grid() {
    let at = world([10.0, 50.0]).map(|v| (v * 512.0).floor() as u32);
    assert_eq!(at, [270, 173]);
    assert!(near(lonlat(world(TOWN)), TOWN));
}

#[test]
fn the_wheel_keeps_the_place_under_the_cursor() {
    let mut seen = Seen::of(MapView { center: TOWN, zoom: 12.0 });
    let cursor = Point::new(120.0, 400.0);
    let before = lonlat(seen.at(BOX, cursor));
    for levels in [2.5, -1.0, 0.5] {
        seen.zoom_at(BOX, cursor, levels);
        assert!(near(lonlat(seen.at(BOX, cursor)), before));
    }
}

/// A side moves across itself only, its opposite stays, and the area does
/// not turn inside out; at a corner both sides move.
#[test]
fn a_side_of_a_turned_area_moves_and_the_angle_stays() {
    let corners = [Point::new(100.0, 300.0), Point::new(300.0, 310.0), Point::new(310.0, 110.0), Point::new(110.0, 100.0)];
    let right = Sides::near(&corners, Point::new(306.0, 210.0)).expect("the right side is held");
    let plane = corners.map(|p| [f64::from(p.x), f64::from(p.y)]);
    let moved = right.moved(plane, [50.0, 40.0], 5.0);
    assert_eq!((moved[0], moved[3]), (plane[0], plane[3]));
    let along = [plane[1][0] - plane[0][0], plane[1][1] - plane[0][1]];
    let now = [moved[1][0] - plane[0][0], moved[1][1] - plane[0][1]];
    assert!((along[0] * now[1] - along[1] * now[0]).abs() < 1e-6 && now[0] > along[0]);
    let inside_out = right.moved(plane, [-5000.0, 0.0], 5.0);
    assert!(inside_out[1][0] > plane[0][0]);
    let both = Sides::near(&corners, corners[2]).expect("the corner is held");
    let grown = both.moved(plane, [30.0, -30.0], 5.0);
    assert_eq!(grown[0], plane[0]);
    assert!(grown[2][0] > plane[2][0] && grown[2][1] < plane[2][1]);
    assert!(Sides::near(&corners, Point::new(200.0, 200.0)).is_none());
}

/// The map asks for what it shows, a click tells the place under it, and
/// a picture that arrived is not asked for again.
#[test]
fn a_map_asks_for_its_tiles_and_tells_where_it_was_clicked() {
    let view = MapView { center: TOWN, zoom: 14.0 };
    let map = DialogControl::Map { id: "map".into(), height: 300.0, view, area: Vec::new(), credit: "© a".into() };
    let mut state = PluginDialogState::new(DialogDef::new("Place").with_control(map));
    let heard = |state: &PluginDialogState, act: fn(&mut iced_test::Simulator<'_, Message>)| -> Vec<(String, DialogValue)> {
        let mut ui = simulator(state.view());
        ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(std::time::Instant::now()))]);
        act(&mut ui);
        ui.into_messages()
            .filter_map(|message| match message {
                Message::PluginDialog(PluginDialogMsg::ControlEvent(_, action, value)) => Some((action, value?)),
                _ => None,
            })
            .collect()
    };
    let asked = heard(&state, |_| {});
    let [(action, DialogValue::MapTiles(tiles))] = &asked[..] else { panic!("{asked:?}") };
    let middle = world(TOWN).map(|v| (v * 16384.0).floor() as u32);
    assert_eq!(action, "tiles");
    assert!(tiles.contains(&MapTileId { zoom: 14, x: middle[0], y: middle[1] }), "{tiles:?}");
    let tiles = tiles.iter().map(|id| MapTile { id: *id, picture: Vec::new() }).collect();
    let update = DialogValue::Map(MapUpdate { tiles, ..MapUpdate::default() });
    state.update_values(HashMap::from([("map".to_string(), update)]));
    assert_eq!(heard(&state, |_| {}), Vec::new());
    let clicked = heard(&state, |ui| {
        ui.point_at(Point::new(230.0, 14.0 + 150.0));
        ui.simulate(iced_test::simulator::click());
    });
    let [(action, DialogValue::MapPoints(points))] = &clicked[..] else { panic!("{clicked:?}") };
    assert_eq!(action, "click");
    assert!((points[0][0] - TOWN[0]).abs() < 1e-3 && (points[0][1] - TOWN[1]).abs() < 1e-3, "{points:?}");
}

/// A dialog that replaces one with the same map has none of its pictures, so
/// the map asks for them again, also when the first ones never arrived.
#[test]
fn a_map_in_a_dialog_that_replaces_another_asks_for_its_tiles() {
    use iced_test::core::{renderer::Headless, shell, window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};

    let _guard = crate::ui::headless_ui_lock();
    let settings = iced_test::core::renderer::Settings::default();
    let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(settings, Some("tiny-skia"))).unwrap();
    let mut cache = Some(Cache::default());
    let mut asked = |state: &PluginDialogState| -> Vec<MapTileId> {
        let mut messages = Vec::new();
        let size = iced::Size::new(700.0, 500.0);
        let mut ui = UserInterface::build(state.view(), size, cache.take().unwrap(), &mut renderer);
        let redraw = iced::Event::Window(iced::window::Event::RedrawRequested(std::time::Instant::now()));
        let _ = ui.update(
            &window::Headless,
            &shell::Waker::noop(),
            &[redraw],
            iced::mouse::Cursor::Unavailable,
            &mut renderer,
            &mut messages,
        );
        cache = Some(ui.into_cache());
        let tiles = messages.into_iter().filter_map(|message| match message {
            Message::PluginDialog(PluginDialogMsg::ControlEvent(_, _, Some(DialogValue::MapTiles(tiles)))) => Some(tiles),
            _ => None,
        });
        tiles.flatten().collect()
    };
    let opened = || {
        let view = MapView { center: TOWN, zoom: 14.0 };
        let map = DialogControl::Map { id: "map".into(), height: 300.0, view, area: Vec::new(), credit: String::new() };
        PluginDialogState::new(DialogDef::new("Place").with_control(map))
    };
    let mut first = opened();
    let tiles = asked(&first);
    assert!(!tiles.is_empty());
    assert_eq!(asked(&first), Vec::new(), "asked for once");
    let pictures = tiles.iter().map(|id| MapTile { id: *id, picture: Vec::new() }).collect();
    let update = DialogValue::Map(MapUpdate { tiles: pictures, ..MapUpdate::default() });
    first.update_values(HashMap::from([("map".to_string(), update)]));
    assert_eq!(asked(&first), Vec::new(), "it has them all");
    assert_eq!(asked(&opened()), tiles, "the pictures went with the first dialog");
    assert_eq!(asked(&opened()), tiles, "the pictures never arrived");
}
