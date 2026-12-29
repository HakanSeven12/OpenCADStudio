use iced::widget::svg::Handle;
use iced_test::simulator::{press_key, Simulator};

use super::*;

const LEFT: mouse::Button = mouse::Button::Left;

type Heard = Vec<(String, Vec<[f32; 2]>)>;

fn send(action: &'static str, points: Vec<[f32; 2]>) -> Message {
    Message::PluginDialog(PluginDialogMsg::ControlEvent(
        "picture".into(),
        action.into(),
        Some(DialogValue::PreviewPoints(points)),
    ))
}

fn image(size: &str) -> Handle {
    let text =
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {size}><path d="M0 0h9v9z"/></svg>"#);
    Handle::from_memory(text.into_bytes())
}

/// A sketch of 100 by 100, or an image of 50 by 25 in a room of 100 by 100,
/// which leaves a strip of 25 above and below it.
fn preview<'a>(on: PointerUse, sketch: bool) -> Element<'a, Message> {
    let (picture, units) = if sketch {
        (sketch_view(&[], 100.0, 100.0), Units::Marks(100.0))
    } else {
        let handle = image(r#"width="50" height="25""#);
        (svg_image(Some(&handle), Some(100.0)), Units::Parts(handle))
    };
    let own = preview_pointer("picture", picture, on, units, send);
    container(own).width(100).height(100).into()
}

enum Act {
    Down(f32, f32),
    Go(f32, f32),
    Up,
    Do(Event),
    /// Events that waited: iced gives them all the last place of the pointer.
    Late(Vec<Event>, Point),
    Rest,
}
use Act::*;

fn heard(own: Element<'_, Message>, acts: impl IntoIterator<Item = Act>) -> Heard {
    let _guard = crate::ui::headless_ui_lock();
    let mut ui = Simulator::with_size(iced::Settings::default(), (400.0, 400.0), own);
    for act in acts {
        let event = match act {
            Late(events, at) => {
                ui.point_at(at);
                ui.simulate(events);
                continue;
            }
            Down(x, y) => {
                ui.point_at(Point::new(x, y));
                Event::Mouse(mouse::Event::ButtonPressed(LEFT))
            }
            Go(x, y) => {
                let position = Point::new(x, y);
                ui.point_at(position);
                Event::Mouse(mouse::Event::CursorMoved { position })
            }
            Up => Event::Mouse(mouse::Event::ButtonReleased(LEFT)),
            Do(event) => event,
            Rest => {
                std::thread::sleep(TELL + Duration::from_millis(5));
                Event::Window(window::Event::RedrawRequested(Instant::now()))
            }
        };
        ui.simulate([event]);
    }
    ui.into_messages()
        .map(|message| match message {
            Message::PluginDialog(PluginDialogMsg::ControlEvent(
                id,
                action,
                Some(DialogValue::PreviewPoints(points)),
            )) => {
                assert_eq!(id, "picture");
                (action, points)
            }
            other => panic!("{other:?}"),
        })
        .collect()
}

fn one(action: &str, points: &[[f32; 2]]) -> (String, Vec<[f32; 2]>) {
    (action.to_owned(), points.to_vec())
}

const ALL: [PointerUse; 3] = [PointerUse::Click, PointerUse::Drag, PointerUse::Live];

#[test]
fn a_click_tells_where() {
    for on in ALL {
        let clicked = heard(preview(on, true), [Down(20.0, 60.0), Up]);
        assert_eq!(clicked, [one("click", &[[20.0, 60.0]])]);
        let clicked = heard(preview(on, false), [Down(20.0, 50.0), Up]);
        assert_eq!(clicked, [one("click", &[[0.2, 0.5]])]);
    }
}

#[test]
fn a_small_move_is_a_click() {
    for sketch in [true, false] {
        for on in ALL {
            let by = |x: f32| {
                heard(
                    preview(on, sketch),
                    [Down(50.0, 50.0), Go(50.0 + x, 50.0), Up],
                )
            };
            let small = by(3.0);
            assert_eq!(small.len(), 1, "{small:?}");
            assert_eq!(small[0].0, "click");
            // Where the press was, not where the pointer went.
            let at = if sketch { 50.0 } else { 0.5 };
            assert_eq!(small[0].1, [[at, at]]);
            assert!(by(5.0).iter().all(|(action, _)| action != "click"));
        }
    }
}

#[test]
fn a_preview_for_clicks_has_no_drag() {
    for sketch in [true, false] {
        let acts = [Down(20.0, 50.0), Go(60.0, 50.0), Rest, Up];
        assert_eq!(
            heard(preview(PointerUse::Click, sketch), acts),
            Heard::new()
        );
    }
}

#[test]
fn a_finished_drag_is_one_event() {
    let acts = || [Down(20.0, 50.0), Go(40.0, 50.0), Rest, Go(60.0, 75.0), Up];
    let told = heard(preview(PointerUse::Drag, true), acts());
    assert_eq!(told, [one("drop", &[[20.0, 50.0], [60.0, 75.0]])]);
    let told = heard(preview(PointerUse::Drag, false), acts());
    assert_eq!(told, [one("drop", &[[0.2, 0.5], [0.6, 1.0]])]);
}

/// It tells at once that it starts, not every move after that, and also the
/// last place of a pointer that rests.
#[test]
fn a_live_drag_tells_where_it_is() {
    let acts = [
        Down(20.0, 50.0),
        Go(30.0, 50.0),
        Go(40.0, 50.0),
        Go(50.0, 50.0),
        Rest,
        Rest,
        Go(60.0, 50.0),
        Go(70.0, 50.0),
        Up,
    ];
    let from = [20.0, 50.0];
    let told = heard(preview(PointerUse::Live, true), acts);
    assert_eq!(
        told,
        [
            one("drag", &[from, [30.0, 50.0]]),
            one("drag", &[from, [50.0, 50.0]]),
            one("drag", &[from, [60.0, 50.0]]),
            one("drop", &[from, [70.0, 50.0]]),
        ]
    );
}

#[test]
fn a_drag_can_end_outside() {
    for on in [PointerUse::Drag, PointerUse::Live] {
        let acts = || [Down(20.0, 50.0), Go(-30.0, 150.0), Up];
        let told = heard(preview(on, true), acts());
        assert_eq!(
            told.last(),
            Some(&one("drop", &[[20.0, 50.0], [-30.0, 150.0]]))
        );
        let told = heard(preview(on, false), acts());
        assert_eq!(told.last(), Some(&one("drop", &[[0.2, 0.5], [-0.3, 2.5]])));
    }
}

#[test]
fn a_drag_that_is_broken_off_does_not_drop() {
    let breaks = [
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        press_key(Named::Escape, None),
        Event::Window(window::Event::Unfocused),
    ];
    for event in breaks {
        let acts = |event| {
            [
                Down(20.0, 50.0),
                Go(60.0, 50.0),
                Do(event),
                Go(70.0, 50.0),
                Up,
            ]
        };
        assert_eq!(
            heard(preview(PointerUse::Drag, true), acts(event.clone())),
            Heard::new()
        );
        let told = heard(preview(PointerUse::Live, true), acts(event.clone()));
        assert_eq!(
            told[1..],
            [one("drag_cancel", &[[20.0, 50.0]])],
            "{event:?}"
        );
    }
}

#[test]
fn the_strips_beside_an_image_are_not_part_of_it() {
    assert_eq!(
        heard(preview(PointerUse::Live, false), [Down(50.0, 10.0), Up]),
        Heard::new()
    );
    assert_eq!(
        heard(preview(PointerUse::Live, true), [Down(120.0, 10.0), Up]),
        Heard::new()
    );
    for size in [r#"width="0" height="0""#, "nonsense"] {
        let handle = match size {
            "nonsense" => Handle::from_memory(b"nonsense".to_vec()),
            size => image(size),
        };
        let picture = svg_image(Some(&handle), Some(100.0));
        let own = preview_pointer(
            "picture",
            picture,
            PointerUse::Live,
            Units::Parts(handle),
            send,
        );
        assert_eq!(
            heard(own, [Down(50.0, 50.0), Go(90.0, 50.0), Up]),
            Heard::new()
        );
    }
}

/// The GPU renderer measures a picture it can't read as 1 by 1, as large as one
/// that is.
#[test]
fn a_picture_of_one_unit_is_not_a_broken_one() {
    assert!(reads(&image(r#"width="1" height="1""#)));
    assert!(!reads(&Handle::from_memory(b"nonsense".to_vec())));
}

/// A sketch draws smaller in a panel with less room than it is wide; its points
/// stay those of its marks.
#[test]
fn the_points_of_a_sketch_that_draws_smaller_are_those_of_its_marks() {
    for (room, scale) in [(50.0, 2.0), (100.0, 1.0), (200.0, 1.0)] {
        let own = container(preview(PointerUse::Drag, true))
            .width(room)
            .into();
        let told = heard(
            own,
            [Down(20.0, 30.0), Up, Down(20.0, 30.0), Go(40.0, 10.0), Up],
        );
        let from = [20.0 * scale, 30.0 * scale];
        let to = [40.0 * scale, 10.0 * scale];
        assert_eq!(
            told,
            [one("click", &[from]), one("drop", &[from, to])],
            "{room}"
        );
    }
}

/// In a list that scrolls the points count from the picture, and a drag goes
/// on outside of the list.
#[test]
fn a_scrolled_preview_counts_from_its_own_corner() {
    let own = || {
        let below = iced::widget::column![
            Space::new().height(80),
            preview(PointerUse::Drag, true),
            Space::new().height(300)
        ];
        Element::from(scrollable(below).height(100))
    };
    let wheel = || {
        let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -50.0 };
        [
            Go(10.0, 10.0),
            Do(Event::Mouse(mouse::Event::WheelScrolled { delta })),
            Rest,
        ]
    };
    let click = heard(own(), wheel().into_iter().chain([Down(20.0, 60.0), Up]));
    assert_eq!(click, [one("click", &[[20.0, 30.0]])]);
    let acts = [Down(20.0, 60.0), Go(20.0, 160.0), Up];
    let drop = heard(own(), wheel().into_iter().chain(acts));
    assert_eq!(drop, [one("drop", &[[20.0, 30.0], [20.0, 130.0]])]);
}

#[test]
fn a_drag_goes_on_in_new_marks_but_not_in_another_preview() {
    let named = |id| {
        preview_pointer(
            id,
            sketch_view(&[], 9.0, 9.0),
            PointerUse::Live,
            Units::Marks(9.0),
            send,
        )
    };
    let mut tree = Tree::new(named("picture"));
    let at = Point::ORIGIN;
    let press = super::Press {
        from: at,
        start: [0.0; 2],
        now: at,
        drag: true,
        told: None,
        moved: false,
    };
    tree.state.downcast_mut::<State>().press = Some(press);
    tree.diff(&mut named("picture"));
    assert!(tree.state.downcast_ref::<State>().press.is_some());
    tree.diff(&mut named("other"));
    assert!(tree.state.downcast_ref::<State>().press.is_none());
}

fn sketch_and_image() -> [DialogControl; 2] {
    let sketch = DialogControl::Sketch {
        id: "sketch".into(),
        width: 100.0,
        height: 100.0,
        items: Vec::new(),
    };
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80"/>"#.to_owned();
    [
        sketch,
        DialogControl::Svg {
            id: "image".into(),
            svg,
            height: Some(100.0),
        },
    ]
}

/// The events of a click all over `view`, in steps of 10 pixels.
fn clicked(view: Element<'_, Message>) -> Vec<String> {
    let _guard = crate::ui::headless_ui_lock();
    let mut ui = Simulator::with_size(iced::Settings::default(), (400.0, 300.0), view);
    for at in (0..1200).map(|n| Point::new((n % 40) as f32 * 10.0, (n / 40) as f32 * 10.0)) {
        ui.point_at(at);
        ui.simulate(iced_test::simulator::click());
    }
    let mut heard: Vec<String> = ui
        .into_messages()
        .filter_map(|message| match message {
            Message::PluginDialog(PluginDialogMsg::ControlEvent(
                id,
                action,
                Some(DialogValue::PreviewPoints(_)),
            )) => Some(format!("{id} {action}")),
            Message::PluginPanel(PluginPanelMsg::Pointer(panel, id, action, _)) => {
                Some(format!("{panel} {id} {action}"))
            }
            _ => None,
        })
        .collect();
    heard.sort();
    heard.dedup();
    heard
}

#[test]
fn a_dialog_preview_reports_only_when_asked() {
    let [sketch, image] = sketch_and_image();
    let plain = DialogDef::new("Sheet")
        .with_control(sketch)
        .with_control(image);
    let state = PluginDialogState::new(plain.clone());
    assert_eq!(clicked(state.view()), Vec::<String>::new());
    let state = PluginDialogState::new(plain.clone().pointer("sketch", PointerUse::Click));
    assert_eq!(clicked(state.view()), ["sketch click"]);
    let both = plain
        .pointer("sketch", PointerUse::Live)
        .pointer("image", PointerUse::Drag);
    let mut state = PluginDialogState::new(both);
    assert_eq!(clicked(state.view()), ["image click", "sketch click"]);
    // The points are no value of the form.
    assert!(state.collect_response_map().is_empty());
    let off = |id: &str| (format!("{id}:enabled"), DialogValue::Enabled(false));
    state.update_values(HashMap::from([off("sketch")]));
    assert_eq!(clicked(state.view()), ["image click"]);
    state.update_values(HashMap::from([off("image")]));
    assert_eq!(clicked(state.view()), Vec::<String>::new());
}

#[test]
fn a_panel_preview_reports_only_when_asked() {
    use crate::ui::window::plugin_panel::{edit_panels, PluginPanelState};
    use ocs_plugin_api::dialog::{PanelDef, PanelStyle};
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let [sketch, image] = sketch_and_image();
        let plain = PanelDef::new("sheet", "Sheet")
            .with_style(style)
            .with_control(sketch)
            .with_control(image);
        let of = |def: PanelDef| {
            let state = PluginPanelState::from_def(def);
            clicked(state.view(1, 380.0, crate::ui::dock::Chrome::default()))
        };
        assert_eq!(of(plain.clone()), Vec::<String>::new(), "{style:?}");
        let both = plain
            .with_pointer("sketch", PointerUse::Live)
            .with_pointer("image", PointerUse::Click);
        assert_eq!(
            of(both.clone()),
            ["sheet image click", "sheet sketch click"],
            "{style:?}"
        );
        assert_eq!(
            of(both.with_disabled("sketch")),
            ["sheet image click"],
            "{style:?}"
        );
    }
    let points = vec![[1.0, 2.0]];
    let message = PluginPanelMsg::Pointer("sheet".into(), "sketch".into(), "click", points.clone());
    let Ok(Some(event)) = edit_panels(&mut Default::default(), message) else {
        panic!("no event")
    };
    assert_eq!(
        (event.control.as_str(), event.action, event.value),
        ("sketch", "click", Some(DialogValue::PreviewPoints(points)))
    );
}

/// The application closes the window on an Escape that nothing took.
#[test]
fn an_escape_is_taken_only_during_a_drag() {
    use iced::event::Status;
    for (to, taken) in [(60.0, Status::Captured), (21.0, Status::Ignored)] {
        let _guard = crate::ui::headless_ui_lock();
        crate::ui::dropdown_list::take_dropdown_escape_captured();
        let own = preview(PointerUse::Live, true);
        let mut ui = Simulator::with_size(iced::Settings::default(), (400.0, 400.0), own);
        ui.point_at(Point::new(20.0, 50.0));
        ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(LEFT))]);
        let position = Point::new(to, 50.0);
        ui.point_at(position);
        ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
        assert_eq!(ui.simulate([press_key(Named::Escape, None)]), [taken]);
        assert_eq!(
            crate::ui::dropdown_list::take_dropdown_escape_captured(),
            taken == Status::Captured
        );
        // A key held down goes on: it must not close the window after the drag.
        let mut held = press_key(Named::Escape, None);
        if let Event::Keyboard(keyboard::Event::KeyPressed { repeat, .. }) = &mut held {
            *repeat = true;
        }
        assert_eq!(ui.simulate([held]), [taken]);
        assert_eq!(
            crate::ui::dropdown_list::take_dropdown_escape_captured(),
            taken == Status::Captured
        );
        assert_eq!(
            ui.simulate([press_key(Named::Escape, None)]),
            [Status::Ignored]
        );
    }
}

/// Notes when the preview wants to be drawn again. Its picture breaks when the
/// window gets the focus, and moves down when it is to close.
struct Watch<'a> {
    own: Preview<'a>,
    down: f32,
    redraws: std::rc::Rc<std::cell::RefCell<Vec<window::RedrawRequest>>>,
}

impl Widget<Message, Theme, Renderer> for Watch<'_> {
    fn tag(&self) -> tree::Tag {
        self.own.tag()
    }
    fn state(&self) -> tree::State {
        self.own.state()
    }
    fn diff(&mut self, tree: &mut Tree) {
        self.own.diff(tree);
    }
    fn size(&self) -> Size<Length> {
        self.own.size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.own
            .layout(tree, renderer, limits)
            .move_to(Point::new(0.0, self.down))
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if matches!(event, Event::Window(window::Event::Focused)) {
            self.own.units = Units::Parts(image(r#"width="0" height="0""#));
        }
        if matches!(event, Event::Window(window::Event::CloseRequested)) {
            self.down = 30.0;
            shell.invalidate_layout();
        }
        self.own
            .update(tree, event, layout, cursor, renderer, shell, viewport);
        self.redraws.borrow_mut().push(shell.redraw_request());
    }
    fn draw(
        &self,
        _: &Tree,
        _: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }
}

fn watched(acts: impl IntoIterator<Item = Act>) -> (Heard, Vec<window::RedrawRequest>) {
    let redraws = std::rc::Rc::default();
    let own = Preview {
        id: "picture",
        picture: sketch_view(&[], 100.0, 100.0),
        on: PointerUse::Live,
        units: Units::Marks(100.0),
        send: Box::new(send),
    };
    let watch = Watch {
        own,
        down: 0.0,
        redraws: std::rc::Rc::clone(&redraws),
    };
    let heard = heard(Element::new(watch), acts);
    (heard, redraws.take())
}

/// A pointer that stops between two reports sends no event of its own.
#[test]
fn a_resting_drag_asks_for_the_time_of_its_next_report() {
    let redraw = Do(Event::Window(
        window::Event::RedrawRequested(Instant::now()),
    ));
    let (told, redraws) = watched([Down(20.0, 50.0), Go(40.0, 50.0), Go(60.0, 50.0), redraw]);
    assert_eq!(told, [one("drag", &[[20.0, 50.0], [40.0, 50.0]])]);
    assert!(
        matches!(redraws.last(), Some(window::RedrawRequest::At(_))),
        "{redraws:?}"
    );
}

#[test]
fn a_picture_that_breaks_ends_its_drag_without_a_word() {
    let broken = Do(Event::Window(window::Event::Focused));
    let (told, _) = watched([Down(20.0, 50.0), Go(40.0, 50.0), broken, Go(60.0, 50.0), Up]);
    assert_eq!(told, [one("drag", &[[20.0, 50.0], [40.0, 50.0]])]);
}

/// The plugin took long to answer: the pointer went on after the button came up.
#[test]
fn a_late_drop_is_where_the_button_came_up() {
    let go = |x| {
        Event::Mouse(mouse::Event::CursorMoved {
            position: Point::new(x, 50.0),
        })
    };
    let up = || Event::Mouse(mouse::Event::ButtonReleased(LEFT));
    let wheel = || {
        let delta = mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 };
        Event::Mouse(mouse::Event::WheelScrolled { delta })
    };
    for on in [PointerUse::Drag, PointerUse::Live] {
        let late = Late(vec![go(60.0), up(), go(90.0)], Point::new(90.0, 50.0));
        let acts = [Go(10.0, 50.0), Down(20.0, 50.0), Go(40.0, 50.0), late];
        let told = heard(preview(on, true), acts);
        assert_eq!(
            told.last(),
            Some(&one("drop", &[[20.0, 50.0], [60.0, 50.0]]))
        );
        // A list that scrolls during the drag moves under the pointer.
        let scrolled = Late(vec![go(60.0)], Point::new(60.0, 70.0));
        let acts = [Down(20.0, 50.0), Go(40.0, 50.0), Do(wheel()), scrolled, Up];
        let told = heard(preview(on, true), acts);
        assert_eq!(
            told.last(),
            Some(&one("drop", &[[20.0, 50.0], [60.0, 70.0]]))
        );
    }
}

/// The answer to a drag can move the picture, for example with a longer text
/// above it.
#[test]
fn the_start_stays_on_the_picture_when_it_moves() {
    let down = Do(Event::Window(window::Event::CloseRequested));
    let (told, _) = watched([Down(20.0, 50.0), Go(40.0, 50.0), down, Go(60.0, 50.0), Up]);
    assert_eq!(
        told.last(),
        Some(&one("drop", &[[20.0, 50.0], [60.0, 20.0]]))
    );
}

/// Outside of the window there is no place of the pointer, only its moves.
#[test]
fn a_track_goes_on_outside_of_the_window() {
    let at = |x: f32| Point::new(x, 5.0);
    let mut track = Track::default();
    assert_eq!(track.go(at(10.0), None), None);
    assert_eq!(track.go(at(10.0), Some(at(110.0))), Some(at(110.0)));
    assert_eq!(track.go(at(-30.0), None), Some(at(70.0)));
    assert_eq!(track.go(at(20.0), Some(at(120.0))), Some(at(120.0)));
}

/// The keyboard or an answer can scroll a list under a pointer that rests.
#[test]
fn a_press_after_a_scroll_starts_from_the_new_place() {
    let position = Point::new(60.0, 50.0);
    let go = Event::Mouse(mouse::Event::CursorMoved { position });
    let scrolled = Late(vec![go], Point::new(60.0, 80.0));
    let acts = [Go(10.0, 50.0), Down(10.0, 80.0), scrolled, Up];
    let told = heard(preview(PointerUse::Drag, true), acts);
    assert_eq!(told, [one("drop", &[[10.0, 80.0], [60.0, 80.0]])]);
}
