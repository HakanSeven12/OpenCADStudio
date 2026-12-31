use super::widgets::is_active_tool;
use super::{panel_measure_key_at, QatPosition, Ribbon, RibbonLayout, StyleContext};
use crate::modules::{IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};
use crate::ui::messages::PanelsMsg;
use crate::ui::ribbon::RibbonMsg;
use rustc_hash::FxHashMap;

#[test]
fn ribbon_layer_list_scrolls_and_selects_across_a_large_filtered_drawing() {
    use crate::ui::message::Message;
    use iced::keyboard::key::Named;
    use iced_test::simulator::Simulator;

    let id = super::widgets::LAYER_COMBO_ID;
    let mut ribbon = Ribbon::new();
    ribbon.set_layers(
        (0..21_036)
            .map(|i| super::LayerInfo {
                name: format!("Survey|Layer-{i:05}"),
                color: iced::Color::WHITE,
                stored_color: document::types::Color::Index(7),
                visible: true,
                frozen: false,
                locked: false,
                vp_frozen: None,
            })
            .collect(),
        "Survey|Layer-00000",
    );
    fn panel(r: &Ribbon) -> Simulator<'_, Message> {
        Simulator::new(
            r.layer_combo_overlay(super::widgets::LAYER_COMBO_ID, (1024., 768.))
                .unwrap(),
        )
    }
    ribbon.toggle_dropdown(id);
    let end_offset = {
        let mut list = panel(&ribbon);
        list.tap_key(Named::ArrowUp);
        list.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
            iced::time::Instant::now(),
        ))]);
        list.into_messages()
            .filter_map(|m| match m {
                Message::Ribbon(RibbonMsg::LayerListScrolled(y)) => Some(y),
                _ => None,
            })
            .last()
            .expect("ArrowUp wraps from the first row to the last row")
    };
    ribbon.edit(RibbonMsg::LayerListScrolled(end_offset));
    assert!(panel(&ribbon).find("Survey|Layer-21035").is_ok());
    ribbon.close_dropdown();
    ribbon.active_layer = "Survey|Layer-21035".into();
    ribbon.toggle_dropdown(id);
    {
        let mut list = panel(&ribbon);
        assert!(list.find("Survey|Layer-21035").is_ok());
        assert!(list.find("Survey|Layer-21000").is_err());
        list.tap_key(Named::ArrowDown);
        list.tap_key(Named::Enter);
        assert!(list.into_messages().any(|m| matches!(m,
            Message::Ribbon(RibbonMsg::LayerChanged(name)) if name == "Survey|Layer-00000"
        )));
    }
    ribbon.edit(RibbonMsg::LayerListScrolled(
        17_000.0 * super::LAYER_ROW_HEIGHT,
    ));
    {
        let mut list = panel(&ribbon);
        assert!(list.find("Survey|Layer-17000").is_ok());
        assert!(list.find("Survey|Layer-00000").is_err());
        assert!(list.find("Survey|Layer-21035").is_err());
    }
    ribbon.edit(RibbonMsg::LayerFilterChanged("lAyEr-1567".into()));
    {
        let mut list = panel(&ribbon);
        assert!(list.find("Survey|Layer-15670").is_ok());
        list.tap_key(Named::ArrowUp);
        list.tap_key(Named::Enter);
        assert!(list.into_messages().any(|m| matches!(m,
            Message::Ribbon(RibbonMsg::LayerChanged(name)) if name == "Survey|Layer-15679"
        )));
    }
    ribbon.edit(RibbonMsg::LayerFilterChanged("no such layer".into()));
    let mut empty = panel(&ribbon);
    empty.tap_key(Named::Enter);
    assert!(!empty
        .into_messages()
        .any(|m| matches!(m, Message::Ribbon(RibbonMsg::LayerChanged(_)))));
}

#[test]
fn layer_search_prefers_prefixes_and_rebuilds_matches_after_a_layer_edit() {
    let layers = |names: &[&str]| {
        names
            .iter()
            .map(|name| super::LayerInfo {
                name: (*name).into(),
                color: iced::Color::WHITE,
                stored_color: document::types::Color::Index(7),
                visible: true,
                frozen: false,
                locked: false,
                vp_frozen: None,
            })
            .collect()
    };
    let mut ribbon = Ribbon::new();
    ribbon.set_layers(layers(&["Outer-Wall", "Wall", "Door", "Walls"]), "Door");
    ribbon.toggle_dropdown(super::qat::QAT_LAYER_COMBO_ID);
    ribbon.edit(RibbonMsg::LayerFilterChanged("WaLl".into()));
    assert_eq!(ribbon.layer_matches, [1, 3]);
    ribbon.set_layers(layers(&["Door", "Outer-Wall"]), "Door");
    assert_eq!(ribbon.layer_matches, [1]);
    ribbon.close_dropdown();
    ribbon.toggle_dropdown(super::widgets::LAYER_COMBO_ID);
    assert!(ribbon.layer_filter.is_empty());
    assert_eq!(ribbon.layer_initial_row, Some(0));
}

#[test]
fn ribbon_layer_list_keeps_a_long_name_on_one_line() {
    use iced_test::simulator::Simulator;

    const LONG: &str = "Site-Plan$0$Level-2-North-Wing-Annotations-10";
    let mut ribbon = Ribbon::new();
    ribbon.set_layers(
        ["Walls", LONG]
            .into_iter()
            .map(|name| super::LayerInfo {
                name: name.into(),
                color: iced::Color::WHITE,
                stored_color: document::types::Color::Index(7),
                visible: true,
                frozen: false,
                locked: false,
                vp_frozen: None,
            })
            .collect(),
        "Walls",
    );
    let mut ui = Simulator::new(
        ribbon
            .layer_combo_overlay(super::widgets::LAYER_COMBO_ID, (1024., 768.))
            .unwrap(),
    );
    let short = ui.find("Walls").unwrap().bounds();
    let long = ui.find(LONG).unwrap().bounds();
    assert_eq!(
        long.height, short.height,
        "a long layer name must stay on one line, as tall as a short one"
    );
}

#[test]
fn ribbon_layer_color_list_swatch_targets_its_row_without_selecting_it() {
    use crate::ui::message::Message;
    use crate::ui::messages::ColorPickTarget;
    use document::types::Color as AcadColor;
    use iced_test::simulator::Simulator;

    for (id, vp_frozen) in [
        (super::widgets::LAYER_COMBO_ID, None),
        (super::qat::QAT_LAYER_COMBO_ID, Some((0, false))),
    ] {
        let mut ribbon = Ribbon::new();
        ribbon.set_layers(
            ["0", "Walls"]
                .into_iter()
                .map(|name| super::LayerInfo {
                    name: name.into(),
                    color: iced::Color::WHITE,
                    stored_color: if name == "0" {
                        AcadColor::Index(7)
                    } else {
                        AcadColor::Index(3)
                    },
                    visible: true,
                    frozen: false,
                    locked: false,
                    vp_frozen,
                })
                .collect(),
            "0",
        );
        let mut ui = Simulator::new(ribbon.layer_combo_overlay(id, (1024., 768.)).unwrap());
        let label = ui.find("Walls").unwrap().bounds();
        ui.point_at(iced::Point::new(label.x - 20., label.center_y()));
        ui.simulate(iced_test::simulator::click());
        let messages: Vec<_> = ui.into_messages().collect();
        let [Message::Panels(PanelsMsg::ToggleRibbonDropdown(target))] = messages.as_slice()
        else {
            panic!("The colour button must open only its own palette");
        };
        assert_eq!(target, &format!("LAYER_COLOR:{id}:Walls"));
        ribbon.open_dropdown = Some(target.clone());
        let palette = ribbon
            .dropdown_overlay(crate::ui::ribbon::DropdownData { win: (1024., 768.), ..Default::default() })
            .unwrap();
        let mut ui = Simulator::new(palette);
        ui.click(crate::t!("Select Color...").as_ref()).unwrap();
        assert!(ui.into_messages().any(|message| matches!(
            message,
            Message::ColorWindow(crate::ui::messages::ColorWindowMsg::OpenColorWindow(ColorPickTarget::RibbonLayer(name), AcadColor::Index(3)))
                if name == "Walls"
        )));
        assert_eq!(ribbon.active_layer, "0");

        let mut ui = Simulator::new(ribbon.layer_combo_overlay(id, (1024., 768.)).unwrap());
        ui.click("Walls").unwrap();
        assert!(ui.into_messages().any(|message| matches!(
            message,
            Message::Ribbon(RibbonMsg::LayerChanged(name)) if name == "Walls"
        )));
    }
}

fn measurement_key(tool_id: &'static str, selected_command: &'static str) -> u64 {
    // Fixed generations: other tests switch the UI font and language
    // while this one runs.
    measurement_key_at((0, 0), tool_id, selected_command)
}

fn measurement_key_at(
    generations: (u32, u64),
    tool_id: &'static str,
    selected_command: &'static str,
) -> u64 {
    let groups = [RibbonGroup {
        title: "Test",
        tools: vec![RibbonItem::LargeTool(ToolDef {
            id: tool_id,
            label: "Test Tool",
            icon: IconKind::Glyph("T"),
            event: ModuleEvent::Command("TEST".to_string()),
        })],
    }];
    let style_ctx = StyleContext {
        property_style_selection: None,
        text_style_names: &[],
        active_text_style: "",
        dim_style_names: &[],
        active_dim_style: "",
        mleader_style_names: &[],
        active_mleader_style: "",
        table_style_names: &[],
        active_table_style: "",
        text_find: "",
        text_height: "",
        dim_layer: "",
        dim_layer_color: None,
        mleader_layer: "",
        mleader_layer_color: None,
    };
    let groups: Vec<_> = groups.iter().collect();
    let mut last_cmd = FxHashMap::default();
    last_cmd.insert("TEST_DROPDOWN", selected_command);
    panel_measure_key_at(generations, &groups, &last_cmd, &style_ctx, None)
}

#[test]
fn panel_measure_fingerprint_is_stable_and_tracks_panel_structure() {
    assert_eq!(
        measurement_key("TEST", "TEST"),
        measurement_key("TEST", "TEST")
    );
    assert_ne!(
        measurement_key("TEST", "TEST"),
        measurement_key("OTHER", "TEST")
    );
    assert_ne!(
        measurement_key("TEST", "TEST"),
        measurement_key("TEST", "OTHER")
    );
}

/// A collapsed panel draws its title on one line, so its button has to
/// be at least as wide as that line or the title runs over the next one.
#[test]
fn collapsed_panel_button_is_as_wide_as_its_one_line_title() {
    use iced::advanced::{layout::Limits, widget::Tree};
    let _one = crate::ui::headless_ui_lock();
    let renderer = iced_test::futures::futures::executor::block_on(
        <iced::Renderer as iced_test::core::renderer::Headless>::new(
            iced_test::core::renderer::Settings::default(),
            std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
        ),
    )
    .expect("headless renderer");
    let width = |mut element: iced::Element<'static, crate::ui::message::Message>| {
        let mut tree = Tree::new(element.as_widget());
        element.as_widget_mut().diff(&mut tree);
        element
            .as_widget_mut()
            .layout(
                &mut tree,
                &renderer,
                &Limits::new(
                    iced::Size::ZERO,
                    iced::Size::new(f32::INFINITY, f32::INFINITY),
                ),
            )
            .size()
            .width
    };
    let title = "Linking & Extraction";
    let line = width(
        iced::widget::text(title)
            .size(super::PANEL_TITLE_SIZE)
            .wrapping(iced::advanced::text::Wrapping::None)
            .into(),
    );
    let button = width(super::collapsed_button(
        title, None, true, false, false, false,
    ));
    assert!(button >= line, "button {button} < title line {line}");
}

/// Panel widths are measured with translated labels, so switching the
/// language must not reuse the old measurements.
#[test]
fn panel_measure_fingerprint_changes_with_the_language() {
    let generations = || {
        (
            crate::sys::ui_font::generation(),
            crate::i18n::language_generation(),
        )
    };
    let before = generations();
    // Reloading English bumps the language generation like any switch,
    // without changing the locale other tests see.
    crate::i18n::set_language(crate::i18n::Language::EnUs)
        .expect("English locale must be available");
    assert_ne!(
        measurement_key_at(before, "TEST", "TEST"),
        measurement_key_at(generations(), "TEST", "TEST")
    );
}

#[test]
fn the_ribbon_under_the_app_title_bar_builds_in_every_state() {
    let mut ribbon = Ribbon::default();
    ribbon.set_in_title_bar(true);
    let places = [
        (QatPosition::TitleBar, false),
        (QatPosition::BeforeTabs, false),
        (QatPosition::BelowRibbon, false),
        (QatPosition::TitleBar, true),
    ];
    for (qat_position, qat_hidden) in places {
        ribbon.set_layout(RibbonLayout {
            qat_position,
            qat_hidden,
            ..RibbonLayout::default()
        });
        for closed in [false, true] {
            std::hint::black_box(ribbon.title_bar_start(closed, false, 3, 1, None));
            let menus = iced::widget::text("File").into();
            std::hint::black_box(ribbon.title_bar_start(closed, false, 3, 1, Some(menus)));
            let qat_in_title = ribbon.qat_placement(closed) == Some(QatPosition::TitleBar);
            // The menus go up where the window holds them, beside the
            // toolbar when that is up there too.
            ribbon.set_window_size((1920.0, 1080.0));
            ribbon
                .title_qat_w
                .store(0f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
            assert!(ribbon.menus_fit_title_bar(closed, false));
            ribbon
                .title_qat_w
                .store(1500f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
            assert_eq!(ribbon.menus_fit_title_bar(closed, false), !qat_in_title);
            ribbon
                .title_qat_w
                .store(0f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
            ribbon.set_window_size((640.0, 1080.0));
            assert!(!ribbon.menus_fit_title_bar(closed, false));
            // The Start tab's three menus fit where all twelve do not.
            assert!(ribbon.menus_fit_title_bar(closed, true));
            std::hint::black_box(ribbon.title_bar_search());
            std::hint::black_box(ribbon.view(None, closed, false, false, 3, 1, false, None));
            let menu_row = iced::widget::text("File").into();
            std::hint::black_box(ribbon.view(
                Some(menu_row),
                closed,
                false,
                false,
                3,
                1,
                false,
                None,
            ));
        }
    }
    // The search box is the title bar's, never the tab row's.
    assert!(!ribbon
        .search_in_tab_row
        .load(std::sync::atomic::Ordering::Relaxed));
}

#[test]
fn a_search_open_for_a_moment_leaves_the_name_in_place() {
    let mut ribbon = Ribbon::default();
    ribbon.set_in_title_bar(true);
    ribbon.set_window_size((1600.0, 900.0));
    ribbon.set_layout(RibbonLayout {
        search_expanded: false,
        ..RibbonLayout::default()
    });
    let at_rest = ribbon.title_bar_room().search;
    ribbon.search.temp_open = true;
    assert_eq!(ribbon.title_bar_room().search, at_rest);
}

#[test]
fn the_title_bar_keeps_the_full_search_box_while_it_has_room() {
    use std::sync::atomic::Ordering::Relaxed;
    let mut ribbon = Ribbon::default();
    ribbon.set_in_title_bar(true);
    // Before the title bar is laid out the window's width decides.
    ribbon.set_window_size((1024.0, 768.0));
    assert!(ribbon.narrow());
    // Logo and toolbar 200 px wide: the box shows while the name keeps
    // its room between the two ends, as the title bar places it.
    ribbon.title_start_w.store(200f32.to_bits(), Relaxed);
    let need = 200.0 + crate::ui::style::ribbon_metrics::TITLE_NAME_ROOM
        - crate::ui::title_bar::name_room(200.0, 200.0, super::search::BOX_W);
    ribbon.set_window_size((need, 768.0));
    assert!(!ribbon.narrow());
    ribbon.set_window_size((need - 1.0, 768.0));
    assert!(ribbon.narrow());
}

#[test]
fn a_floating_panel_leaves_its_row_but_keeps_its_slot() {
    let mut ribbon = Ribbon::default();
    let draw = ribbon
        .modules
        .iter()
        .position(|module| module.id() == "draw")
        .unwrap();
    let before: Vec<_> = ribbon.groups_for(draw).map(|g| g.title).collect();
    let mut layout = RibbonLayout::default();
    layout.floating.push(super::FloatingPanel {
        key: "draw/Modify".into(),
        module_id: "draw".into(),
        ..super::FloatingPanel::default()
    });
    ribbon.set_layout(layout);
    let row: Vec<_> = ribbon.groups_for(draw).map(|g| g.title).collect();
    assert!(!row.contains(&"Modify"));
    assert_eq!(row.len() + 1, before.len());
    // It is still one of the tab's panels, in its place, and its tools
    // are still found.
    let shown: Vec<_> = ribbon.shown_groups(draw).map(|g| g.title).collect();
    assert_eq!(shown, before);
    assert!(ribbon.tool_for_command("TRIM").is_some());
}

#[test]
fn a_dropped_panel_floats_on_top_once_and_contextual_ones_stay() {
    let mut ribbon = Ribbon::default();
    assert!(ribbon.float_panel("draw", "Draw", 300.0, 200.0));
    assert!(ribbon.float_panel("draw", "Modify", 500.0, 200.0));
    let z: Vec<u32> = ribbon.layout.floating.iter().map(|p| p.z).collect();
    assert_eq!(z, [1, 2]);
    let draw = &ribbon.layout.floating[0];
    assert_eq!(
        (draw.key.as_str(), draw.x, draw.y),
        ("draw/Draw", 300.0, 200.0)
    );
    // Not twice, not a panel that does not exist, not a contextual tab's.
    assert!(!ribbon.float_panel("draw", "Draw", 0.0, 0.0));
    assert!(!ribbon.float_panel("draw", "Gone", 0.0, 0.0));
    let block_editor = ribbon
        .modules
        .iter()
        .find(|module| module.id() == "block_editor")
        .and_then(|module| module.ribbon_groups().first())
        .map(|group| group.title);
    if let Some(title) = block_editor {
        assert!(!ribbon.float_panel("block_editor", title, 0.0, 0.0));
    }
    assert_eq!(ribbon.layout.floating.len(), 2);
}

#[test]
fn block_test_close_panel_extends_draw_only_while_testing() {
    let mut ribbon = Ribbon::default();
    let draw = ribbon
        .modules
        .iter()
        .position(|module| module.id() == "draw")
        .unwrap();
    assert!(!ribbon
        .modules
        .iter()
        .any(|module| module.id() == "block_test"));
    let ordinary: Vec<_> = ribbon.groups_for(draw).map(|group| group.title).collect();
    assert!(!ordinary.contains(&"Close"));
    ribbon.set_block_editing(true);
    ribbon.set_block_editing(false);
    ribbon.set_block_testing(true);
    assert_eq!(ribbon.active, draw);
    let testing: Vec<_> = ribbon.groups_for(draw).map(|group| group.title).collect();
    assert_eq!(&testing[..ordinary.len()], ordinary.as_slice());
    assert_eq!(testing.last(), Some(&"Close"));
    ribbon.toggle_collapsed_panel("Close");
    ribbon.set_block_testing(false);
    assert!(ribbon.collapsed_open.is_none());
    assert_eq!(
        ribbon
            .groups_for(draw)
            .map(|group| group.title)
            .collect::<Vec<_>>(),
        ordinary
    );
    ribbon.set_block_editing(true);
    assert_eq!(ribbon.modules[ribbon.active].id(), "block_editor");
}

#[test]
fn block_palette_highlight_follows_the_app_state_passed_to_the_view() {
    // The Block Palette button highlight is derived from the app's
    // authoritative `show_block_palette`, threaded into the view at render
    // time: the ribbon keeps no second copy that a BLOCKPALETTE / close
    // handler must remember to keep in sync.
    let ribbon = Ribbon::default();
    let on = ribbon.toggle_state(true);
    assert!(is_active_tool("BLOCKPALETTE", &None, &on));
    let off = ribbon.toggle_state(false);
    assert!(!is_active_tool("BLOCKPALETTE", &None, &off));
}

#[test]
fn a_saved_layout_orders_and_hides_panels_and_tabs() {
    let mut ribbon = Ribbon::default();
    let index = |ribbon: &Ribbon, id: &str| {
        ribbon
            .modules
            .iter()
            .position(|module| module.id() == id)
            .unwrap()
    };
    let draw = index(&ribbon, "draw");
    let insert = index(&ribbon, "insert");
    let titles = |ribbon: &Ribbon, tab: usize| -> Vec<&'static str> {
        ribbon.groups_for(tab).map(|group| group.title).collect()
    };
    let default = titles(&ribbon, draw);
    assert_eq!(&default[..2], ["Draw", "Modify"]);
    assert!(ribbon.is_default_layout());

    let mut layout = RibbonLayout::default();
    layout.panel_order.insert(
        "draw".into(),
        vec!["draw/Modify".into(), "draw/Draw".into()],
    );
    layout.hidden_panels.insert("draw/Block".into());
    layout.hidden_tabs.insert("draw".into());
    ribbon.select(draw);
    ribbon.set_layout(layout);
    assert!(!ribbon.is_default_layout());

    // The hidden tab on show gives way to the first tab still shown.
    assert_ne!(ribbon.active, draw);
    assert!(ribbon.tab_hidden(draw));
    assert!(!ribbon.tab_hidden(insert));

    let arranged = titles(&ribbon, draw);
    assert_eq!(&arranged[..2], ["Modify", "Draw"]);
    assert!(!arranged.contains(&"Block"));
    assert_eq!(arranged.len(), default.len() - 1);
    // Insert's own Block panel is a different panel and stays.
    assert!(titles(&ribbon, insert).contains(&"Block"));
}

#[test]
fn a_drop_saves_the_new_order_and_hidden_panels_keep_their_place() {
    let mut ribbon = Ribbon::default();
    let draw = ribbon
        .modules
        .iter()
        .position(|module| module.id() == "draw")
        .unwrap();
    let titles = |ribbon: &Ribbon| -> Vec<&'static str> {
        ribbon.groups_for(draw).map(|group| group.title).collect()
    };
    let default = titles(&ribbon);
    assert_eq!(&default[..3], ["Draw", "Modify", "Annotation"]);

    // Modify is hidden; Annotation is dropped before Draw.
    ribbon.layout.hidden_panels.insert("draw/Modify".into());
    let mut shown: Vec<String> = titles(&ribbon).iter().map(|t| t.to_string()).collect();
    let annotation = shown.remove(1);
    shown.insert(0, annotation);
    ribbon.reorder_panels("draw", &shown);

    let saved = &ribbon.layout.panel_order["draw"];
    assert_eq!(&saved[..3], ["draw/Annotation", "draw/Modify", "draw/Draw"]);
    assert_eq!(saved.len(), default.len());
    assert_eq!(&titles(&ribbon)[..2], ["Annotation", "Draw"]);

    ribbon.layout.hidden_panels.clear();
    assert_eq!(&titles(&ribbon)[..3], ["Annotation", "Modify", "Draw"]);
}

#[test]
fn escape_returns_from_a_list_in_a_slide_out_then_closes_the_panel() {
    let mut ribbon = Ribbon::default();
    ribbon.toggle_dropdown("modify_extension");
    ribbon.toggle_dropdown("DRAWORDER_TYPES");
    assert!(ribbon.dropdown_open("DRAWORDER_TYPES"));

    assert!(ribbon.escape_extension());
    assert!(!ribbon.dropdown_open("DRAWORDER_TYPES"));
    assert_eq!(ribbon.open_dropdown.as_deref(), Some("modify_extension"));
    assert!(ribbon.escape_extension());
    assert_eq!(ribbon.open_dropdown, None);
}
