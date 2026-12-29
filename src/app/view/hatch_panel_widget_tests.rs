//! The Hatch panel through the real widget tree, headless: in HATCH and
//! in HATCHEDIT on an existing hatch.
use super::*;
use iced::futures::{executor::block_on, stream, FutureExt, StreamExt};
use iced_test::core::{renderer::Headless, shell, window};
use iced_test::futures::subscription;
use iced_test::runtime::user_interface::{Cache, UserInterface};
use iced_test::simulator::Simulator;
use crate::ui::messages::HistoryMsg;

const SIZE: iced::Size = iced::Size::new(1600.0, 900.0);

fn hatching() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    // The floating panel beside the ribbon's Hatch tab.
    app.theme.model_space.hatch_dialog_mode = 1;
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = 1;
    let _ = app.dispatch_command("HATCH");
    assert!(
        app.tabs[1]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_settings()))
            .is_some(),
        "HATCH runs"
    );
    app
}

fn kind(app: &OpenCADStudio) -> u8 {
    let settings = app.tabs[app.active_tab]
        .active_cmd
        .as_ref()
        .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_settings()))
        .expect("HATCH still runs");
    crate::ui::window::hatch_panel::kind_code(&settings.fill)
}

fn label(key: &str) -> String {
    crate::i18n::loader().get_attr("hatch-panel", key)
}

/// One mouse event through the app the way the running program handles it:
/// the widgets see it, the app takes their messages, the view is rebuilt.
fn mouse(
    app: &mut OpenCADStudio,
    renderer: &mut iced::Renderer,
    cache: &mut Cache,
    at: iced::Point,
    event: iced::mouse::Event,
) -> Vec<String> {
    let mut ui = UserInterface::build(app.view_main(), SIZE, std::mem::take(cache), renderer);
    let mut messages = Vec::new();
    let events = [iced::Event::Mouse(event)];
    let (_, statuses) = ui.update(
        &window::Headless,
        &shell::Waker::noop(),
        &events,
        iced::mouse::Cursor::Available(at),
        renderer,
        &mut messages,
    );
    *cache = ui.into_cache();
    let window = window::Id::unique();
    for recipe in subscription::into_recipes(app.subscription()) {
        let events: Vec<_> = events
            .iter()
            .zip(&statuses)
            .map(|(event, status)| subscription::Event::Interaction {
                window,
                event: event.clone(),
                status: *status,
            })
            .collect();
        let mut output = recipe.stream(Box::pin(stream::iter(events)));
        while let Some(Some(message)) = output.next().now_or_never() {
            messages.push(message);
        }
    }
    let seen = messages.iter().map(|m| format!("{m:?}")).collect();
    for message in messages {
        let _ = app.update(message);
    }
    seen
}

fn spots(app: &OpenCADStudio) -> (iced::Point, Vec<iced::Point>) {
    let mut ui = Simulator::with_size(Default::default(), SIZE, app.view_main());
    let b = ui.find(label("type")).unwrap().visible_bounds().unwrap();
    let list = iced::Point::new(b.x + 150.0, b.center_y());
    let rows = (0..4)
        .map(|n| iced::Point::new(list.x, b.center_y() + 10.8 + 21.6 * (n as f32 + 0.5)))
        .collect();
    (list, rows)
}

fn renderer() -> iced::Renderer {
    block_on(iced::Renderer::new(
        iced_test::core::renderer::Settings::default(),
        Some("tiny-skia"),
    ))
    .expect("headless renderer")
}

/// Click at `at` through the live loop (move, press, release).
fn click(
    app: &mut OpenCADStudio,
    renderer: &mut iced::Renderer,
    cache: &mut Cache,
    at: iced::Point,
) {
    use iced::mouse::{Button, Event as M};
    for event in [
        M::CursorMoved { position: at },
        M::ButtonPressed(Button::Left),
        M::ButtonReleased(Button::Left),
    ] {
        let _ = mouse(app, renderer, cache, at, event);
    }
}

/// Picks "User defined", the fourth row of the open Type list.
fn choose_user_defined(app: &mut OpenCADStudio) {
    let (list, rows) = spots(app);
    let mut renderer = renderer();
    let mut cache = Cache::default();
    click(app, &mut renderer, &mut cache, list);
    click(app, &mut renderer, &mut cache, rows[3]);
}

#[test]
fn the_type_list_switches_a_new_hatch_to_user_defined() {
    let _guard = crate::headless_ui_lock();
    let mut app = hatching();
    choose_user_defined(&mut app);
    assert_eq!(kind(&app), 3, "Type is User defined");
}

/// A solid hatch over (0,0)–(10,10), selected, with HATCHEDIT started on it.
fn editing_hatch() -> (OpenCADStudio, document::Handle) {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
    let mut app = OpenCADStudio::new_for_test();
    // The floating panel beside the ribbon's Hatch tab.
    app.theme.model_space.hatch_dialog_mode = 1;
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
            .into_iter()
            .map(|p| document::types::Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    let handle = app.tabs[i]
        .scene
        .add_entity(document::EntityType::Hatch(Box::new(hatch)));
    app.tabs[i].scene.select_entity(handle, true);
    let _ = app.dispatch_command("HATCHEDIT");
    (app, handle)
}

fn the_hatch(app: &OpenCADStudio, handle: document::Handle) -> document::entities::Hatch {
    match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
        Some(document::EntityType::Hatch(hatch)) => (**hatch).clone(),
        other => panic!("hatch expected, got {other:?}"),
    }
}

/// HATCHEDIT on a hatch shows the Hatch panel filled from that hatch, the
/// way HATCH shows it for a new one. Before, HATCHEDIT had no panel, so the
/// Type (and every other panel setting) of an existing hatch could not be
/// changed there.
#[test]
fn hatchedit_shows_the_hatch_panel_for_the_hatch() {
    let _guard = crate::headless_ui_lock();
    let (app, _) = editing_hatch();
    let i = app.active_tab;
    let command = app.tabs[i].active_cmd.as_ref().expect("HATCHEDIT runs");
    assert_eq!(command.name(), "HATCHEDIT");
    let settings = command.hatch_panel().and_then(|c| c.hatch_settings()).expect("HATCHEDIT shows the panel");
    assert_eq!(
        kind(&app),
        0,
        "Type is Solid, from the hatch: {:?}",
        settings.fill
    );
    let mut ui = Simulator::with_size(Default::default(), SIZE, app.view_main());
    assert!(ui.find(label("type")).is_ok(), "the panel is on screen");
}

/// Type → User defined, then OK, turns the solid hatch into a user-defined
/// one, in one undo step.
#[test]
fn hatchedit_panel_ok_changes_the_hatch_type() {
    let _guard = crate::headless_ui_lock();
    let (mut app, handle) = editing_hatch();
    let i = app.active_tab;
    choose_user_defined(&mut app);
    assert_eq!(kind(&app), 3, "Type is User defined");
    let _ = app.update(Message::HatchPanel(
        crate::ui::window::hatch_panel::HatchPanelMsg::Accept,
    ));
    assert!(app.tabs[i].active_cmd.is_none(), "OK ends HATCHEDIT");
    let hatch = the_hatch(&app, handle);
    assert_eq!(
        hatch.pattern_type,
        document::entities::HatchPatternType::UserDefined
    );
    assert!(!hatch.is_solid, "no longer solid");
    // User-defined lines are built from angle + spacing when drawn.
    assert_eq!(hatch.pattern.name, "_USER");

    let _ = app.update(Message::History(HistoryMsg::Undo));
    let hatch = the_hatch(&app, handle);
    assert!(hatch.is_solid, "one undo brings the solid fill back");
}

#[test]
fn hatchedit_separate_on_ok_keeps_holes_with_their_region_and_undoes_as_one_edit() {
    use crate::ui::window::hatch_panel::HatchPanelMsg;
    use document::entities::{BoundaryEdge, BoundaryPath, PolylineEdge};
    use document::types::Vector2;

    let _guard = crate::headless_ui_lock();
    let (mut app, handle) = editing_hatch();
    let i = app.active_tab;
    let path = |x, y, size| {
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            vec![Vector2::new(x, y), Vector2::new(x + size, y),
                Vector2::new(x + size, y + size), Vector2::new(x, y + size)],
            true,
        )));
        path
    };
    let mut hatch = the_hatch(&app, handle);
    hatch.paths.extend([path(2.0, 2.0, 2.0), path(20.0, 0.0, 10.0)]);
    app.tabs[i].scene.update_entity(document::EntityType::Hatch(Box::new(hatch)));

    let _ = app.update(Message::HatchPanel(HatchPanelMsg::Separate(true)));
    let _ = app.update(Message::HatchPanel(HatchPanelMsg::Accept));
    let counts = |app: &OpenCADStudio| {
        let mut counts: Vec<_> = app.tabs[i].scene.session.document.entities()
            .filter_map(|entity| match entity {
                document::EntityType::Hatch(hatch) => Some(hatch.paths.len()),
                _ => None,
            })
            .collect();
        counts.sort_unstable();
        counts
    };
    assert_eq!(counts(&app), [1, 2]);
    assert_eq!(the_hatch(&app, handle).paths.len(), 2);
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(counts(&app), [3]);
}

/// Moved to a locked layer in the same edit, the hatch is still separated, and every
/// piece goes to that layer.
#[test]
fn a_hatch_moved_to_a_locked_layer_is_separated_first() {
    use document::entities::{BoundaryEdge, BoundaryPath, PolylineEdge};
    use document::types::Vector2;

    let _guard = crate::headless_ui_lock();
    let (mut app, handle) = editing_hatch();
    let i = app.active_tab;
    let mut hatch = the_hatch(&app, handle);
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[20.0, 0.0], [30.0, 0.0], [30.0, 10.0]].map(|p| Vector2::new(p[0], p[1])).to_vec(),
        true,
    )));
    hatch.paths.push(path);
    app.tabs[i].scene.update_entity(document::EntityType::Hatch(Box::new(hatch)));
    let mut layer = document::tables::Layer::new("LOCKED");
    layer.flags.locked = true;
    app.tabs[i].scene.session.document.layers.add(layer).unwrap();

    let before = app.tabs[i].active_cmd.as_ref()
        .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_panel_edit()))
        .map(|(_, before, _)| before.clone())
        .expect("the edit of the panel");
    let mut after = before.clone();
    after.separate = true;
    after.layer = Some("LOCKED".to_string());
    app.apply_hatch_panel_edit(handle, &before, &after);
    let pieces: Vec<_> = app.tabs[i].scene.session.document.entities()
        .filter_map(|entity| match entity {
            document::EntityType::Hatch(hatch) => Some((hatch.paths.len(), hatch.common.layer.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(pieces, [(1, "LOCKED".to_string()), (1, "LOCKED".to_string())]);
}

/// The scale representations of an annotative hatch hold its boundary too: each
/// separated hatch has its own, with its own region.
#[test]
fn separated_annotative_hatches_share_no_scale_data() {
    use crate::scene::annotative;
    use document::entities::{BoundaryEdge, BoundaryPath, PolylineEdge};
    use document::objects::{ObjectContextKind, ObjectType};
    use document::types::Vector2;

    let _guard = crate::headless_ui_lock();
    let (mut app, handle) = editing_hatch();
    let i = app.active_tab;
    let mut hatch = the_hatch(&app, handle);
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[20.0, 0.0], [30.0, 0.0], [30.0, 10.0]].map(|p| Vector2::new(p[0], p[1])).to_vec(),
        true,
    )));
    hatch.paths.push(path);
    let scene = &mut app.tabs[i].scene;
    scene.update_entity(document::EntityType::Hatch(Box::new(hatch)));
    let scale = scene.creation_annotation_scale_handle().expect("a current annotation scale");
    let doc = &mut scene.session.document;
    annotative::set_entity_annotative(doc, handle, true);
    annotative::create_annotation_context(doc, handle, scale);
    let pieces = scene.separate_hatch(handle);
    assert_eq!(pieces.len(), 2);
    let doc = &scene.session.document;
    let mut seen = std::collections::HashSet::new();
    for piece in pieces {
        let entity = doc.get_entity(piece).unwrap();
        assert!(seen.insert(entity.common().xdictionary_handle.expect("a dictionary")));
        let document::EntityType::Hatch(hatch) = entity else { panic!("a hatch") };
        let contexts = annotative::annotation_context_objects_for_entity(doc, entity);
        assert_eq!(contexts.len(), 1);
        let Some(ObjectType::ObjectContextData(data)) = doc.objects.get(&contexts[0].0) else {
            panic!("scale data")
        };
        let ObjectContextKind::HatchScale(value) = &data.kind else { panic!("of a hatch") };
        assert_eq!(value.loops.len(), hatch.paths.len());
    }
}

/// Cancel leaves the hatch as it was.
#[test]
fn hatchedit_panel_cancel_leaves_the_hatch() {
    let _guard = crate::headless_ui_lock();
    let (mut app, handle) = editing_hatch();
    let i = app.active_tab;
    choose_user_defined(&mut app);
    let _ = app.update(Message::HatchPanel(
        crate::ui::window::hatch_panel::HatchPanelMsg::Cancel,
    ));
    assert!(app.tabs[i].active_cmd.is_none(), "Cancel ends HATCHEDIT");
    assert!(the_hatch(&app, handle).is_solid);
}

/// Each HATCHEDIT shows the picked hatch's own values. What was typed into
/// the panel for one hatch (its scale, its transparency) stayed in the
/// panel's boxes, so the next hatch edited showed the first one's numbers.
#[test]
fn hatchedit_panel_does_not_keep_what_was_typed_for_the_last_hatch() {
    use crate::ui::window::hatch_panel::HatchPanelMsg;
    let _guard = crate::headless_ui_lock();
    let (mut app, handle) = editing_hatch();
    let _ = app.update(Message::HatchPanel(HatchPanelMsg::Scale("7".into())));
    let _ = app.update(Message::HatchPanel(HatchPanelMsg::Transparency("40".into())));
    let _ = app.update(Message::HatchPanel(HatchPanelMsg::Cancel));

    let i = app.active_tab;
    app.tabs[i].scene.select_entity(handle, true);
    let _ = app.dispatch_command("HATCHEDIT");
    assert!(app.tabs[i].active_cmd.is_some(), "HATCHEDIT runs again");
    let drafts = &app.hatch_ui.hatch_drafts;
    assert_eq!(drafts.scale, None, "no scale typed for this edit");
    assert_eq!(drafts.transparency, None, "no transparency typed for this edit");
}

/// The colour a new hatch will get is named and shown, not left as "Use
/// current" beside an empty square; the panel and the tab draw both from here.
#[test]
fn the_colour_section_names_and_shows_the_colour_the_hatch_gets() {
    use crate::ui::window::hatch_panel::{hatch_color_label, HatchPanelMsg};
    use document::types::Color;
    let _guard = crate::headless_ui_lock();
    let mut app = hatching();
    let i = app.active_tab;
    let seen = |app: &OpenCADStudio| {
        let settings = app.running_hatch_settings().expect("HATCH runs");
        let defaults = app.hatch_defaults(&settings);
        (hatch_color_label(&settings, &defaults), defaults.shown)
    };
    let layer = app.tabs[i].active_layer.clone();
    let doc = &mut app.tabs[i].scene.session.document;
    doc.layers.get_mut(&layer).unwrap().color = Color::Index(1);
    assert_eq!(seen(&app), ("ByLayer".to_string(), Some((255, 0, 0))));

    app.tabs[i].scene.session.document.header.current_entity_color = Color::Index(5);
    assert_eq!(seen(&app), ("Blue".to_string(), Some((0, 0, 255))));

    let _ = app.update(Message::HatchPanel(HatchPanelMsg::Color("Green".into())));
    assert_eq!(seen(&app), ("Green".to_string(), Some((0, 255, 0))));

    let mut ui = Simulator::with_size(Default::default(), SIZE, app.view_main());
    assert!(ui.find(crate::t!("Colors").into_owned()).is_ok(), "a section of its own");
}

/// The transparency can be dragged as well as typed: a click near the far
/// end of the bar beside the panel's box sets that value, and the box shows it.
#[test]
fn the_transparency_slider_sets_what_the_box_shows() {
    let _guard = crate::headless_ui_lock();
    let mut app = hatching();
    app.tabs[app.active_tab].scene.selection.borrow_mut().view.vp_size = (1300.0, 740.0);
    let b = {
        // The tab names it too: the panel's is the lower one.
        use iced_test::core::widget;
        let mut renderer = renderer();
        let mut ui =
            UserInterface::build(app.view_main(), SIZE, Cache::default(), &mut renderer);
        let mut find = iced_test::Selector::find_all(label("transparency"));
        ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
        let widget::operation::Outcome::Some(found) = widget::Operation::finish(&find) else {
            panic!("no transparency")
        };
        found
            .iter()
            .filter_map(|text| text.visible_bounds())
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .expect("the row is on screen")
    };
    // The panel's padding on both sides and the room left for its scroll bar.
    let right = b.x + crate::ui::window::hatch_panel::WIDTH - 20.0 - 8.0;
    let (mut renderer, mut cache) = (renderer(), Cache::default());
    let at = iced::Point::new(right - 3.0, b.center_y());
    click(&mut app, &mut renderer, &mut cache, at);
    let set = app.running_hatch_settings().unwrap().transparency.expect("a value is set");
    assert!((85..=90).contains(&set), "{set}");
    assert_eq!(app.hatch_ui.hatch_drafts.transparency, Some(set.to_string()));
}

/// In a short window (a raised UI scale leaves fewer units of height) the
/// panel's OK and Cancel stay on screen: its settings scroll above them.
#[test]
fn the_panel_buttons_stay_on_screen_in_a_short_window() {
    let _guard = crate::headless_ui_lock();
    let mut app = hatching();
    let short = iced::Size::new(1200.0, 520.0);
    app.win_size = (short.width, short.height);
    // The drawing area in that window, as its resize reports it.
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (900.0, 380.0);
    let mut ui = Simulator::with_size(Default::default(), short, app.view_main());
    for key in ["ok", "cancel"] {
        let found = ui.find(label(key)).expect("the button is there");
        let b = found.bounds();
        let seen = found.visible_bounds();
        assert!(
            seen.is_some_and(|v| (v.height - b.height).abs() < 0.5 && b.y + b.height <= short.height),
            "{key} at {b:?}, seen {seen:?}, window {short:?}"
        );
    }
}
