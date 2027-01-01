#[cfg(test)]
#[path = "trim_hatch_tests.rs"]
mod trim_hatch_tests;

#[cfg(test)]
#[path = "unsuitable_pick_tests.rs"]
mod unsuitable_pick_tests;

use super::*;
use crate::ui::window::block_definition::BlockDefMsg;

/// All command-line history text joined by newlines. Kept at module scope so
/// the behaviour suites below do not each carry a copy.
fn all_output(app: &OpenCADStudio) -> String {
    app.command_line
        .history
        .iter()
        .map(|e| e.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}


#[cfg(test)]
mod command_replacement_tests;

#[cfg(test)]
mod trim_extend_history_tests;

#[cfg(test)]
mod parametric_constraint_undo_tests;

#[cfg(test)]
mod offset_appearance_tests;

#[cfg(test)]
mod last_object_tests;

#[cfg(test)]
mod block_field_travel_tests;
mod block_file_parameter_tests;

#[cfg(test)]
mod paste_block_undo_tests;

mod hatch_ucs_tests;

#[cfg(test)]
#[path = "tests/hatch_height_tests.rs"]
mod hatch_height_tests;
#[path = "tests/hatch_rounding_tests.rs"]
mod hatch_rounding_tests;
#[cfg(test)]
mod centre_mark_ucs_tests;

#[cfg(test)]
mod paste_ucs_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod delobj_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod thicken_tests;

#[cfg(test)]
mod dispatched_command_task_tests;

/// BEDIT behavior characterization tests.
#[cfg(test)]
mod bedit_characterization_tests;

#[cfg(test)]
mod block_base_point_tests;

#[cfg(test)]
mod annotative_insert_tests;

#[cfg(test)]
mod sweep_path_end_tests;

#[cfg(test)]
mod copytolayer_tests;

#[cfg(test)]
mod gather_until_enter_tests;

#[cfg(test)]
mod selection_history_tests;

#[cfg(test)]
mod dash_layer_properties_tests {
    use crate::app::OpenCADStudio;

    fn app_with_layer() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("-LAYER NEW WALLS");
        app
    }

    fn layer(app: &OpenCADStudio) -> &document::tables::Layer {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .layers
            .get("WALLS")
            .expect("WALLS layer")
    }

    /// A quoted name or description keeps its spaces, as in AutoCAD.
    #[test]
    fn dash_layer_takes_quoted_names_with_spaces() {
        let mut app = app_with_layer();
        let _ = app.run_command_line(r#"-LAYER NEW "Power Cables""#);
        let _ = app.run_command_line(r#"-LAYER D "outer walls" WALLS"#);
        let _ = app.run_command_line(r#"-LAYER R WALLS "Main Walls""#);
        let layers = &app.tabs[app.active_tab].scene.session.document.layers;
        assert!(layers.get("Power Cables").is_some());
        assert!(layers.get("WALLS").is_none());
        assert_eq!(layers.get("Main Walls").expect("renamed").description, "outer walls");
    }

    #[test]
    fn dash_layer_sets_transparency_and_description() {
        let mut app = app_with_layer();
        let _ = app.run_command_line("-LAYER TR 50 WALLS");
        let _ = app.run_command_line("-LAYER D walls WALLS");

        assert_eq!(
            layer(&app).transparency,
            document::types::Transparency::from_percent(0.5)
        );
        assert_eq!(layer(&app).description, "walls");
    }

    #[test]
    fn dash_layer_plot_flag_is_visible_in_the_layer_list() {
        let mut app = app_with_layer();
        let _ = app.run_command_line("-LAYER PLOT NOPLOT WALLS");
        assert!(!layer(&app).is_plottable);

        let listed = app.automation_op(r#"{"op":"layers"}"#);
        let walls = listed["layers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["name"] == "WALLS")
            .expect("WALLS listed");
        assert_eq!(walls["plottable"], false);
        assert_eq!(walls["transparency"], 0);
        assert_eq!(walls["description"], "");
    }
}

#[cfg(test)]
mod attedit_dash_tests;

#[cfg(test)]
mod layer_filter_tests;

#[cfg(test)]
mod dim_update_regen_tests;

#[cfg(test)]
mod mleader_align_tests;

mod mission_suites;

#[cfg(test)]
mod mission_m100_tests;

/// #2588: POLYGON takes the inscribed/circumscribed option after the centre
/// and a typed radius, as the reference does.
#[cfg(test)]
mod polygon_flow_tests {
    use crate::app::OpenCADStudio;

    fn polygon(app: &OpenCADStudio) -> Vec<(f64, f64)> {
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::LwPolyline(polyline) => Some(
                    polyline
                        .vertices
                        .iter()
                        .map(|v| (v.location.x, v.location.y))
                        .collect(),
                ),
                _ => None,
            })
            .expect("a polygon was drawn")
    }

    fn drawn(line: &str) -> Vec<(f64, f64)> {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line(line);
        polygon(&app)
    }

    #[test]
    fn a_typed_radius_draws_an_inscribed_polygon_with_its_bottom_edge_level() {
        let vertices = drawn("POLYGON 6 0,0 I 10");
        assert_eq!(vertices.len(), 6);
        for (x, y) in &vertices {
            assert!((x.hypot(*y) - 10.0).abs() < 1e-9, "vertex on the circle");
        }
        let lowest: Vec<_> = vertices
            .iter()
            .filter(|(_, y)| {
                (*y - vertices.iter().map(|v| v.1).fold(f64::MAX, f64::min)).abs() < 1e-9
            })
            .collect();
        assert_eq!(lowest.len(), 2, "bottom edge level: {vertices:?}");
    }

    #[test]
    fn circumscribed_takes_the_radius_to_the_edge_midpoints() {
        let vertices = drawn("POLYGON 4 0,0 C 10");
        assert_eq!(vertices.len(), 4);
        for (x, y) in &vertices {
            assert!(
                (x.abs() - 10.0).abs() < 1e-9 && (y.abs() - 10.0).abs() < 1e-9,
                "{vertices:?}"
            );
        }
    }

    #[test]
    fn enter_at_the_option_keeps_the_default_and_a_picked_point_finishes() {
        let vertices = drawn("POLYGON 5 0,0  0,8");
        assert_eq!(vertices.len(), 5);
        assert!(
            vertices
                .iter()
                .any(|(x, y)| x.abs() < 1e-9 && (y - 8.0).abs() < 1e-9),
            "{vertices:?}"
        );
    }
}

/// #2593: MEASUREGEOM Quick names the edges its lines reach and measures
/// the closed area a click lands in.
#[cfg(test)]
mod measuregeom_quick_tests;

/// #1912: with Dynamic Input on, Down lists the step's options at the
/// cursor; Enter picks the highlighted one. Ctrl+9 hides the command line.
#[cfg(test)]
mod dynamic_options_tests {
    use crate::ui::window::shortcuts::ShortcutMsg;
    use crate::app::{ArrowKey, Message, OpenCADStudio};

    fn down() -> Message {
        Message::ArrowKeyPressed {
            direction: ArrowKey::Down,
            shortcut: "DOWN".into(),
            extend_selection: false,
        }
    }

    #[test]
    fn down_lists_the_options_and_enter_picks_one() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.prefs.dyn_input = true;
        let _ = app.run_command_line("CIRCLE");
        let _ = app.update(down());
        assert!(app.context_menu_open(), "Down opens the options");
        // CIRCLE's first option is 3P; Enter picks it.
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Finalize));
        assert!(!app.context_menu_open());
        let prompt = app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .unwrap()
            .prompt();
        assert!(prompt.to_uppercase().contains("FIRST POINT"), "{prompt}");
    }

    #[test]
    fn down_without_dynamic_input_or_options_does_nothing() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.prefs.dyn_input = false;
        let _ = app.run_command_line("CIRCLE");
        let _ = app.update(down());
        assert!(!app.context_menu_open());
    }

    #[test]
    fn ctrl_9_hides_and_shows_the_command_line() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let key = if cfg!(target_os = "macos") {
            "CMD+9"
        } else {
            "CTRL+9"
        }
        .to_string();
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed(key.clone())));
        assert!(app.prefs.command_line_hidden);
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed(key)));
        assert!(!app.prefs.command_line_hidden);
    }
}

/// #2195: undo and redo bring back the view each step was made in.
#[cfg(test)]
mod undo_view_tests {
    use crate::app::{Message, OpenCADStudio};

    #[test]
    fn undo_returns_to_where_the_change_was_made() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let made_at = app.tabs[i].scene.view_state.camera.borrow().target;
        let _ = app.run_command_line("LINE 0,0 10,0 ");
        // Look somewhere far away.
        app.tabs[i].scene.view_state.camera.borrow_mut().target = glam::DVec3::new(1.0e6, 1.0e6, 0.0);
        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
        assert!(app.tabs[i].scene.view_state.camera.borrow().target.distance(made_at) < 1e-9);
        app.tabs[i].scene.view_state.camera.borrow_mut().target = glam::DVec3::new(-5.0e5, 0.0, 0.0);
        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Redo));
        assert!(app.tabs[i].scene.view_state.camera.borrow().target.distance(made_at) < 1e-9);
    }
}

/// #2033: Alt+letter opens a menu-bar menu as a keyboard-driven menu, and
/// every row of the idle shortcut menu has a letter.
#[cfg(test)]
mod menu_keyboard_tests {
    use crate::ui::window::shortcuts::ShortcutMsg;
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::popup::context_menu::MenuRow;

    #[test]
    fn alt_letter_opens_the_menu_bar_menu() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.prefs.show_menu_bar = true;
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ALT+F".into())));
        let file = app.ribbon.menu_set.menus().iter().position(|menu| {
            crate::ui::menu_bar::shown_title(&menu.title) == "File"
        });
        assert_eq!(app.menus.menu_bar_open, Some((file.expect("File"), 1)));
        // The next ask is a new one, also for the same menu.
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ALT+F".into())));
        assert_eq!(app.menus.menu_bar_open.map(|(_, seq)| seq), Some(2));
    }

    #[test]
    fn the_idle_shortcut_menu_has_letters() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let menu = app.current_context_menu();
        let items = menu.rows.iter().filter_map(|row| match row {
            MenuRow::Item(item) => Some(item),
            _ => None,
        });
        for item in items {
            assert!(item.mnemonic.is_some(), "{}", item.label);
        }
    }
}

/// Copy, scale and viewport command coverage.
#[cfg(test)]
mod copy_and_viewport_commands;

#[cfg(test)]
mod polar_array_height_tests;

#[cfg(test)]
mod drawn_height_tests;

#[cfg(test)]
mod array_zoom_extents_tests {
    use crate::app::OpenCADStudio;
    use crate::scene::assoc_array::AssocArraySpec;

    /// Zoom extents (ZOOM E, a double click of the middle button) frames
    /// every item of an associative array of a rectangle, not only the first:
    /// the items after the first render as stubs of one prototype, and those
    /// must count like the wires they stand for.
    #[test]
    fn zoom_extents_frames_every_item_of_a_rectangle_array() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let reply = app.automation_op(r#"{"op":"run","cmd":"RECTANG 0,0 10,5"}"#);
        assert_eq!(reply["status"], "completed", "{reply}");
        let i = app.active_tab;
        let rectangle = app.tabs[i]
            .scene
            .session.document
            .entities()
            .last()
            .map(|entity| entity.common().handle)
            .unwrap();
        app.handle_assoc_array(
            vec![rectangle],
            AssocArraySpec::Rectangular {
                levels: 1,
                level_spacing: 1.0,
                columns: 4,
                rows: 4,
                column_spacing: 20.0,
                row_spacing: 30.0,
            },
            None,
        );

        app.tabs[i].scene.fit_all();
        let (min, max) = app.tabs[i]
            .scene
            .view_state.camera
            .borrow()
            .fitted_model_bounds()
            .expect("zoom extents fitted the drawing");
        assert!(min.abs_diff_eq(glam::DVec3::ZERO, 1e-9), "min {min:?}");
        assert!(
            max.abs_diff_eq(glam::DVec3::new(70.0, 95.0, 0.0), 1e-9),
            "max {max:?}, want the last item's far corner (70, 95)"
        );
    }
}

#[cfg(test)]
mod array_and_viewport_options;
#[cfg(test)]
mod insert_and_dimstyle_commands;
/// Per-viewport layer overrides and style commands.
#[cfg(test)]
mod layer_and_style_commands;

/// XREF and sheet-set command coverage.
#[cfg(test)]
mod xref_and_sheet_set_tests;

#[cfg(test)]
mod selection_and_attribute_sync_tests;
mod spline_fit_profile_tests;

#[cfg(test)]
mod block_link_tests;

#[cfg(test)]
mod text_mask_tests {
    use crate::app::OpenCADStudio;

    /// A mask is a wipeout around the text, so it must turn with the text.
    /// The old bounds were the axis-aligned box of the rotated glyph wires,
    /// and the rectangle built from it covered far more than the text did —
    /// on a 45-degree label it hid a large square of the drawing around it.
    #[test]
    fn a_rotated_text_gets_a_mask_that_turns_with_it() {
        use document::entities::Text;
        use document::types::Vector3;

        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut text = Text::with_value("MASK", Vector3::new(20.0, 20.0, 0.0));
        text.height = 2.0;
        text.rotation = std::f64::consts::FRAC_PI_4;
        let handle = app.tabs[i]
            .scene
            .add_entity(document::EntityType::Text(Box::new(text)));
        app.tabs[i].scene.select_entities(&[handle]);

        let _ = app.run_command_line("TEXTMASK");
        let _ = app.feed_active_cmd("");

        let wipeout = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Wipeout(wipeout) => Some(wipeout.clone()),
                _ => None,
            })
            .expect("the text is masked");
        assert_ne!(
            wipeout.clip_type,
            document::entities::WipeoutClipType::Rectangular,
            "a rotated text needs a turned polygon, not an axis-aligned box"
        );
        let corners = wipeout.world_boundary_vertices();
        assert_eq!(corners.len(), 4);
        // The first edge follows the text's 45-degree rotation.
        let (dx, dy) = (corners[1].x - corners[0].x, corners[1].y - corners[0].y);
        assert!(
            dx.abs() > 0.2 && dy.abs() > 0.2,
            "the mask edge must not stay on an axis: {dx}, {dy}"
        );
        assert!(
            (dx.abs() - dy.abs()).abs() < 1e-6,
            "the mask edge turns 45 degrees: {dx}, {dy}"
        );
    }
}

#[cfg(test)]
mod change_properties_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::{Color, Vector3};

    fn color_of(app: &OpenCADStudio, handle: document::Handle) -> Color {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .get_entity(handle)
            .expect("the object stays")
            .common()
            .color
    }

    /// CHPROP's prompt offers "name / 1-255 / ByLayer", but its parser read
    /// the value as a bare index, so every named colour and ByLayer itself was
    /// rejected as invalid. The objects kept their old colour.
    #[test]
    fn chprop_color_accepts_the_names_and_bylayer_its_prompt_offers() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = app.tabs[i].scene.add_entity(document::EntityType::Line(
            Line::from_points(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0)),
        ));
        app.tabs[i].scene.select_entities(&[line]);

        let _ = app.run_command_line("CHPROP COLOR GREEN");
        assert_eq!(color_of(&app, line), Color::Index(3), "a named colour");

        let _ = app.run_command_line("CHPROP COLOR BYLAYER");
        assert_eq!(color_of(&app, line), Color::ByLayer, "ByLayer itself");

        let _ = app.run_command_line("CHPROP COLOR CHARTREUSE");
        assert_eq!(
            color_of(&app, line),
            Color::ByLayer,
            "an unknown colour leaves the object alone"
        );
    }
}

#[cfg(test)]
mod table_style_tests;

#[cfg(test)]
mod layer_command_tests {
    use crate::app::OpenCADStudio;
    use document::types::Color;

    fn layer_color(app: &OpenCADStudio, name: &str) -> Color {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .layers
            .get(name)
            .map(|layer| layer.color)
            .expect("the layer exists")
    }

    /// The layer manager's colour prompt accepts a name as readily as an ACI
    /// index, and the layer may come before or after the colour. The plain
    /// LAYER command used to take a number only, in name-first order, so
    /// `LAYER COLOR WALLS RED` and `LAYER COLOR 3 WALLS` both failed.
    #[test]
    fn layer_color_takes_the_names_and_either_order() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("LAYER NEW WALLS");

        let _ = app.run_command_line("LAYER COLOR WALLS RED");
        assert_eq!(layer_color(&app, "WALLS"), Color::Index(1));

        let _ = app.run_command_line("LAYER COLOR 3 WALLS");
        assert_eq!(layer_color(&app, "WALLS"), Color::Index(3));

        let _ = app.run_command_line("LAYER COLOR WALLS CHARTREUSE");
        assert_eq!(
            layer_color(&app, "WALLS"),
            Color::Index(3),
            "an unknown colour leaves the layer alone"
        );
    }
}

#[cfg(test)]
mod layer_tool_tests;

#[cfg(test)]
mod attedit_one_at_a_time_tests {
    use crate::app::OpenCADStudio;
    use document::entities::{AttributeEntity, Insert};
    use document::types::Vector3;

    fn two_typed_references() -> (OpenCADStudio, document::Handle, document::Handle) {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut make = |name: &str, value: &str| {
            let mut insert = Insert::new(name, Vector3::ZERO);
            insert
                .attributes
                .push(AttributeEntity::new("NUMBER".into(), value.into()));
            app.tabs[i]
                .scene
                .add_entity(document::EntityType::Insert(Box::new(insert)))
        };
        let alpha = make("ALPHA", "111");
        let beta = make("BETA", "222");
        (app, alpha, beta)
    }

    /// The one-at-a-time branch still asks for the block, tag and value
    /// specifications, so it must edit the reference those specs name —
    /// not fall back to a bare `ATTEDIT` that re-asks for a pick despite
    /// the selection and the specs.
    #[test]
    fn attedit_one_at_a_time_opens_the_editor_on_the_specified_reference() {
        let (mut app, alpha, beta) = two_typed_references();
        let i = app.active_tab;
        app.tabs[i].scene.select_entities(&[alpha, beta]);

        let _ = app.run_command_line("-ATTEDIT");
        let _ = app.feed_script_line("Y");
        let _ = app.feed_script_line("BETA");
        let _ = app.feed_script_line("");
        let _ = app.feed_script_line("");

        assert_eq!(
            app.attribute_editor.attr_editor_handle,
            Some(beta),
            "the editor must open on the reference the block name specification names"
        );
        assert_eq!(app.attribute_editor.attr_editor_rows.len(), 1);
    }
}

#[cfg(test)]
mod viewport_annotation_sync_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Viewport;
    use document::EntityType;

    /// The status pill's sync action re-links the viewport it describes to
    /// its annotation scale, from the headless dispatch path. A clean round
    /// trip: the viewport has the scale stored, the stored link is cleared,
    /// and the sync message re-establishes it.
    #[test]
    fn the_sync_action_relinks_a_viewport_to_its_scale() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let handle = {
            let i = app.active_tab;
            let scene = &mut app.tabs[i].scene;
            scene.add_layout("P1").unwrap();
            scene.session.current_layout = "P1".to_string();
            let mut viewport = Viewport::new();
            viewport.width = 200.0;
            viewport.height = 100.0;
            let handle = scene
                .session.document
                .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "P1")
                .unwrap();
            assert!(scene.add_scale("1:100", 1.0, 100.0));
            assert!(scene.set_viewport_scale_named_for(handle, "1:100").is_some());
            // Clear the link the render paths see, as a drawing from an
            // older file or a bad reference would carry.
            scene
                .session.document
                .set_viewport_annotation_scale(handle, document::Handle::NULL);
            assert_eq!(
                scene.session.document.viewport_annotation_scale(handle),
                Some(document::Handle::NULL)
            );
            handle
        };

        let _ = app.update(crate::app::Message::Viewport(crate::ui::messages::ViewportMsg::SyncViewportAnnotationScale));

        let scene = &mut app.tabs[app.active_tab].scene;
        let stored = scene.session.document.viewport_annotation_scale(handle);
        let named = scene
            .scale_handle_ensuring("1:100")
            .expect("the 1:100 scale exists");
        assert_eq!(
            stored,
            Some(named),
            "the sync action links the viewport the pill describes"
        );
    }
}



#[cfg(test)]
mod data_extraction_tests;

#[cfg(test)]
mod attsync_order_tests;

#[cfg(test)]
mod battman_tests {
    use crate::app::OpenCADStudio;
    use document::entities::{AttributeDefinition, AttributeEntity, Insert};
    use document::EntityType;
    use document::types::Vector3;

    /// BATTMAN asks the picked reference's block for its definitions and
    /// writes the edited list back to the block, tag-for-tag, values kept.
    /// The reference an editing session renames keeps the value it held.
    #[test]
    fn battman_applies_the_edited_definition_to_its_references() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "PANEL",
            Vector3::ZERO,
            vec![EntityType::AttributeDefinition(Box::new(AttributeDefinition {
                insertion_point: Vector3::new(2.0, 2.0, 0.0),
                height: 1.0,
                ..AttributeDefinition::new("TAGGED".into(), "Tag".into(), String::new())
            }))],
        );
        let mut insert = Insert::new("PANEL", Vector3::new(100.0, 100.0, 0.0));
        insert
            .attributes
            .push(AttributeEntity::new("TAGGED".into(), "kept".into()));
        let reference = app.tabs[i]
            .scene
            .add_entity(EntityType::Insert(Box::new(insert)));

        app.tabs[i].scene.select_entities(&[reference]);
        let _ = app.dispatch_command("BATTMAN");
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::AttMan),
            "BATTMAN opens on the picked reference's block"
        );

        let _ = app.update(crate::app::Message::AttMan(
            crate::ui::window::attman_dialog::AttManMsg::Tag("RENAMED".to_string()),
        ));
        let _ = app.update(crate::app::Message::AttMan(
            crate::ui::window::attman_dialog::AttManMsg::Apply,
        ));

        let document = &app.tabs[i].scene.session.document;
        let EntityType::Insert(insert) = document.get_entity(reference).expect("reference")
        else {
            panic!("not an insert");
        };
        let tags: Vec<String> = insert.attributes.iter().map(|a| a.tag.clone()).collect();
        assert_eq!(tags, vec!["RENAMED".to_string()]);
        let values: Vec<String> = insert
            .attributes
            .iter()
            .map(|a| a.get_value().to_string())
            .collect();
        assert_eq!(values, vec!["kept".to_string()]);
    }
}



#[cfg(test)]
mod hatch_panel_edit_tests;

#[cfg(test)]
mod group_roundtrip_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::Vector3;

    fn scratch_path(tag: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join(format!("ocs-groups-{tag}.dwg"));
        (dir, path)
    }

    /// Groups are document objects with real records: they must survive the
    /// round trip through the file, with their membership, the same as every
    /// other object. The mission this pins claimed they were missing.
    #[test]
    fn a_group_survives_a_save_and_reload() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let a = app.tabs[app.active_tab].scene.add_entity(
            document::EntityType::Line(Line::from_points(
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(10.0, 0.0, 0.0),
            )),
        );
        let b = app.tabs[app.active_tab].scene.add_entity(
            document::EntityType::Line(Line::from_points(
                Vector3::new(0.0, 5.0, 0.0),
                Vector3::new(10.0, 5.0, 0.0),
            )),
        );
        let i = app.active_tab;
        app.tabs[i].scene.create_group("FRAME".to_string(), vec![a, b]);
        let (_scratch_dir, path) = scratch_path("roundtrip");
        let saved = app.automation_op(&format!(r#"{{"op":"save","path":"{}"}}"#, path.display().to_string().replace('\\', "/")));
        assert_eq!(saved["ok"], true, "the save reported success: {saved}");
        let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{}"}}"#, path.display().to_string().replace('\\', "/")));
        assert_eq!(opened["ok"], true, "the open reported success: {opened}");

        let groups: Vec<String> = app.tabs[app.active_tab]
            .scene
            .session.groups()
            .map(|group| group.name.clone())
            .collect();
        assert_eq!(groups, vec!["FRAME".to_string()]);
        let _ = std::fs::remove_file(&path);
    }
}



#[cfg(test)]
mod copy_draw_order_tests;

#[cfg(test)]
mod dimension_query_tests {
    use crate::app::OpenCADStudio;

    /// The automation query answers for a dimension like it does for the
    /// other entity families: the measured value and the style it was
    /// drawn with, so a caller can read a drawing's dimensions without
    /// opening each entity record.
    #[test]
    fn a_dimension_query_reports_its_measurement_and_style() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("DIMLINEAR 0,0 10,0 5,2");

        let r = app.automation_op(
            r#"{"op":"query","type":"DIMENSION","detail":"full","fields":["measurement","style"]}"#,
        );
        assert_eq!(r["ok"], true, "{r}");
        let entity = &r["entities"][0];
        let measurement = entity["measurement"]
            .as_f64()
            .expect("measurement is numeric");
        assert!((measurement - 10.0).abs() < 1e-6, "measurement: {measurement}");
        assert_eq!(entity["style"], "ISO-25", "the drawing's current style");
    }
}

#[cfg(test)]
mod dim_baseline_chain_tests {
    use crate::app::OpenCADStudio;

    /// DIMBASELINE takes the last dimension as its base and grows the
    /// series from the first extension line origin: a typed origin
    /// produces one more dimension of the same style, measured from the
    /// base's first origin, spaced by DIMDLI.
    #[test]
    fn dimbaseline_continues_the_series_from_the_last_dimension() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("DIMLINEAR 0,0 10,0 5,2");
        let _ = app.run_command_line("DIMBASELINE");
        let _ = app.feed_script_line("15,3");
        let _ = app.feed_script_line("");

        let dims: Vec<_> = app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Dimension(dimension) => Some(dimension.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(dims.len(), 2, "one base dimension and one baseline dimension");
        let measured: Vec<f64> = dims.iter().map(|d| d.measurement()).collect();
        assert!(
            measured
                .iter()
                .any(|m| (*m - 10.0).abs() < 1e-6),
            "the base measures 10: {measured:?}"
        );
        assert!(
            measured
                .iter()
                .any(|m| (*m - 15.0).abs() < 1e-6),
            "the baseline dimension measures from the shared first origin to the typed one: {measured:?}"
        );
    }
}

#[cfg(test)]
mod dim_continue_chain_tests {
    use crate::app::OpenCADStudio;

    /// DIMCONTINUE chains from the last dimension: each typed origin
    /// starts where the previous dimension ended, so a series of
    /// endpoints measures as a running chain.
    #[test]
    fn dimcontinue_chains_from_the_last_dimension_end() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("DIMLINEAR 0,0 10,0 5,2");
        let _ = app.run_command_line("DIMCONTINUE");
        let _ = app.feed_script_line("18,0");
        let _ = app.feed_script_line("");

        let dims: Vec<_> = app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Dimension(dimension) => Some(dimension.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(dims.len(), 2, "one base dimension and one continued dimension");
        let measured: Vec<f64> = dims.iter().map(|d| d.measurement()).collect();
        assert!(
            measured
                .iter()
                .any(|m| (*m - 10.0).abs() < 1e-6),
            "the base measures 10: {measured:?}"
        );
        assert!(
            measured
                .iter()
                .any(|m| (*m - 8.0).abs() < 1e-6),
            "the continued dimension runs from the base's end to the typed origin: {measured:?}"
        );
    }
}

#[cfg(test)]
mod dim_inspect_window_tests {
    use crate::app::OpenCADStudio;
    use crate::ui::window::dim_inspect_dialog::DimInspectMsg;
    use crate::app::Message;

    /// The inspection window stamps the dimensions it opened on: the
    /// shape, label and rate ride the dimension's extension data, in one
    /// undo step, and the same read answers the window when it opens
    /// again on an already inspected dimension.
    #[test]
    fn the_inspection_window_stamps_the_selected_dimension() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("DIMLINEAR 0,0 10,0 5,2");
        let i = app.active_tab;
        let dim = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Dimension(_) => Some(entity.common().handle),
                _ => None,
            })
            .expect("the dimension was placed");
        app.tabs[i].scene.select_entities(&[dim]);

        let _ = app.run_command_line("DIMINSPECT");

        assert!(
            app.dialogs.dim_inspect_dialog.is_some(),
            "the window opened on the selected dimension"
        );

        let _ = app.update(Message::DimInspect(DimInspectMsg::LabelOn(true)));
        let _ = app.update(Message::DimInspect(DimInspectMsg::Label("QCS".into())));
        let _ = app.update(Message::DimInspect(DimInspectMsg::RateOn(true)));
        let _ = app.update(Message::DimInspect(DimInspectMsg::Rate("100%".into())));
        let _ = app.update(Message::DimInspect(DimInspectMsg::Ok));

        let entity = app.tabs[i]
            .scene
            .session.document
            .get_entity(dim)
            .expect("the dimension survived");
        let inspection = crate::entities::dim_inspect::read(&entity.common().extended_data)
            .expect("the inspection was written");
        assert_eq!(inspection.label.as_deref(), Some("QCS"));
        assert_eq!(inspection.rate.as_deref(), Some("100%"));
        assert!(app.dialogs.dim_inspect_dialog.is_none(), "the window closed on Ok");

        // The window reads its current values back from the dimension.
        app.tabs[i].scene.select_entities(&[dim]);
        let _ = app.run_command_line("DIMINSPECT");
        let state = app
            .dialogs.dim_inspect_dialog
            .as_ref()
            .expect("the window reopened");
        assert_eq!(state.label, "QCS", "the stored label is shown");
        assert!(state.any_inspected, "the dimension reports as inspected");
    }
}

#[cfg(test)]
mod join_command_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::Vector3;

    fn fresh_line(app: &mut OpenCADStudio, x1: f64, x2: f64) -> document::Handle {
        app.tabs[app.active_tab].scene.add_entity(
            document::EntityType::Line(Line::from_points(
                Vector3::new(x1, 0.0, 0.0),
                Vector3::new(x2, 0.0, 0.0),
            )),
        )
    }

    /// Pickfirst JOIN: two collinear lines selected together merge into
    /// the one line that spans both, and the consumed piece is erased.
    #[test]
    fn join_merges_collinear_lines_selected_together() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let first = fresh_line(&mut app, 0.0, 10.0);
        let second = fresh_line(&mut app, 10.0, 18.0);
        app.tabs[i].scene.select_entities(&[first, second]);

        let _ = app.run_command_line("JOIN");

        let lines: Vec<_> = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Line(line) => Some(line.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 1, "two collinear lines joined into one: {lines:?}");
        let line = &lines[0];
        let xs = [line.start.x, line.end.x];
        assert_eq!(xs.iter().cloned().reduce(f64::min), Some(0.0), "{line:?}");
        assert_eq!(xs.iter().cloned().reduce(f64::max), Some(18.0), "{line:?}");
    }
}

#[cfg(test)]
mod array_surface_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::Vector3;

    fn out(app: &OpenCADStudio) -> String {
        app.command_line.history_plain_text().trim().to_string()
    }

    /// ARRAYRECT on the pickfirst selection runs to its associative
    /// array from the command line: typed row and column counts and
    /// spacings produce the array entity, and the source geometry is
    /// consumed by it.
    #[test]
    fn arrayrect_builds_the_associative_array_from_the_preselection() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = app.tabs[i].scene.add_entity(
            document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            )),
        );
        app.tabs[i].scene.select_entities(&[line]);

        let _ = app.run_command_line("ARRAYRECT");
        let _ = app.feed_script_line("3");
        let _ = app.feed_script_line("2");
        let _ = app.feed_script_line("10");
        let _ = app.feed_script_line("5");

        assert!(
            out(&app).contains("associative array created"),
            "the command reports the array: {}",
            out(&app)
        );
        assert!(
            app.tabs[i].scene.session.document.get_entity(line).is_none(),
            "the source line is consumed by the array"
        );
        let inserts = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Insert(_)))
            .count();
        assert!(inserts >= 1, "the array item entity exists");
    }
}

#[cfg(test)]
mod scale_rotate_copy_tests;

#[cfg(test)]
mod attedit_editor_tests {
    use crate::app::OpenCADStudio;
    use document::entities::{AttributeEntity, Insert};
    use document::types::Vector3;

    fn attributed_insert() -> (OpenCADStudio, document::Handle) {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut insert = Insert::new("TITLEBLOCK", Vector3::new(0.0, 0.0, 0.0));
        insert
            .attributes
            .push(AttributeEntity::new("TITLE".into(), "old".into()));
        let handle = app.tabs[i].scene.add_entity(document::EntityType::Insert(Box::new(insert)));
        (app, handle)
    }

    /// Bare EATTEDIT opens the interactive attribute editor on the
    /// selected reference instead of ending silently: the editor's rows
    /// list the reference's attributes with their current values.
    #[test]
    fn eattedit_opens_the_editor_on_the_selected_reference() {
        let (mut app, handle) = attributed_insert();
        let i = app.active_tab;
        app.tabs[i].scene.select_entities(&[handle]);

        let _ = app.run_command_line("EATTEDIT");

        assert_eq!(
            app.attribute_editor.attr_editor_rows.len(),
            1,
            "the editor opened on the reference's one attribute"
        );
        assert_eq!(
            app.attribute_editor.attr_editor_rows[0].value,
            "old",
            "the row shows the attribute's current value"
        );
    }
}

#[cfg(test)]
mod count_mode_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Insert;
    use document::types::Vector3;

    fn out(app: &OpenCADStudio) -> String {
        app.command_line.history_plain_text().trim().to_string()
    }

    /// COUNT C (Count Selection) takes the preselection as its target:
    /// the count is announced, count mode is on with the picked blocks
    /// as its target, and the number answers COUNTNUMBER afterwards.
    #[test]
    fn count_selection_counts_the_preselected_inserts() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "VALVE",
            Vector3::ZERO,
            vec![document::EntityType::Circle(document::entities::Circle::new())],
        );
        let mut handles = Vec::new();
        for n in 0..3 {
            let insert = Insert::new("VALVE", Vector3::new(n as f64 * 30.0, 0.0, 0.0));
            handles.push(app.tabs[i].scene.add_entity(document::EntityType::Insert(Box::new(insert))));
        }
        app.tabs[i].scene.select_entities(&handles);

        let _ = app.run_command_line("COUNT C");

        assert!(out(&app).contains("3 found"), "the count announced: {}", out(&app));
        let mode = app.tabs[i].count.as_ref().expect("count mode is on");
        assert_eq!(mode.count(&app.tabs[i].scene.session.document), 3, "the mode counts the picked blocks");
    }
}

#[cfg(test)]
mod select_by_handle_tests {
    use crate::app::OpenCADStudio;
    use document::entities::{Insert, Line};
    use document::types::Vector3;

    /// Selecting by explicit handles (hex, as `query` returns them) takes
    /// what was named: a line and a block reference named together both end
    /// up selected, and the selection survives the op, so a following
    /// command acts on both.
    #[test]
    fn select_by_handles_selects_every_named_entity() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = app.tabs[i].scene.add_entity(document::EntityType::Line(
            Line::from_points(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0)),
        ));
        let insert = app.tabs[i].scene.add_entity(document::EntityType::Insert(
            Box::new(Insert::new("VALVE", Vector3::new(30.0, 0.0, 0.0))),
        ));

        let r = app.automation_op(&format!(
            r#"{{"op":"select","handles":["{:X}","{:X}"]}}"#,
            line.value(),
            insert.value()
        ));

        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["selected"], 2, "both named entities are selected: {r}");
        let selected: Vec<document::Handle> = app.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        assert!(selected.contains(&line) && selected.contains(&insert), "{selected:?}");
    }
}


// The Block Definition dialog's whole flow is message-driven: BLOCK opens the
// band over the current selection, the typed fields update its state, and
// applying commits through the same CreateBlockWithOptions result as -BLOCK.
mod block_definition_dialog_tests;


// -BLOCK from the command line: the name and base point steps run through
// the active command, and a preselection stands in for the select-objects
// step, so the block is defined in one pass.
mod dash_block_command_line_tests;


// -INSERT takes its name and insertion point on one command line and places
// a reference of the named definition at that point.
mod dash_insert_placement_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::entities::{EntityType, Line};
    use document::types::Vector3;

    #[test]
    fn dash_insert_places_the_named_block_at_the_typed_point() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "GEAR",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );

        let _ = app.run_command_line("-INSERT GEAR 5,5");
        // Classic -INSERT keeps asking after the point: the line's trailing
        // Enter accepted the X scale <1> default, Y scale follows.
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("classic -INSERT asks the scale factors next")
                .prompt(),
            "Enter Y scale factor <use X scale factor>:"
        );
        let _ = app.feed_command(StepInput::Enter);
        let _ = app.feed_command(StepInput::Enter);

        assert!(
            app.tabs[i].active_cmd.is_none(),
            "name and point complete the placement: prompt={:?} out={:?}",
            app.tabs[i]
                .active_cmd
                .as_ref()
                .map(|c| (c.name(), c.prompt())),
            app.command_line.history_plain_text()
        );
        assert!(app.command_line.last_error.is_none());
        let insert = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Insert(ins) if ins.block_name == "GEAR" => Some(ins.clone()),
                _ => None,
            })
            .expect("-INSERT places a reference of the named definition");
        assert_eq!(
            insert.insert_point,
            Vector3::new(5.0, 5.0, 0.0),
            "the reference lands on the typed point"
        );
        assert_eq!(
            app.tabs[i].insname, "GEAR",
            "the placed name is remembered for the next INSERT"
        );
    }
}


// The Scale option presets the factor before the insertion point, so the
// placement completes with that scale instead of asking the classic scale
// prompts.
mod dash_insert_scale_option_tests;


// BEDIT entered from the command line with a single reference preselected
// jumps straight into that block's editor; BSAVE saves and stays, and BCLOSE
// leaves.
mod bedit_command_line_entry_tests;


// The whole dynamic-block chain - author a Linear parameter, attach a Move
// action, save, close, then drag the placed reference's parameter grip - is
// driven here through the public command surface rather than scene calls.
mod dynamic_block_command_surface_tests;


mod placed_reference_property_tests;


// BPARAMETERSET composes an authored parameter with its action editor. An
// unrecognised label must be refused with the advertised message and must
// leave the editor document and its history untouched.
mod unsupported_parameter_set_tests {
    use super::super::*;
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;

    #[test]
    fn an_unsupported_parameter_set_label_is_refused_without_changing_the_editor() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "PANEL",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let reference = app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Insert(Box::new(Insert::new("PANEL", Vector3::ZERO))))
            .unwrap();
        app.tabs[i].dirty = false;
        app.tabs[i].scene.select_entity(reference, true);
        let _ = app.run_command_line("BEDIT");
        let i = app.active_tab;
        assert!(app.tabs[i].active_block_edit_session().is_some());

        let before = app.tabs[i].scene.session.document.clone();
        let history = app.tabs[i].history.undo_stack.len();

        let _ = app.run_command_line("BPARAMETERSET Radar Set");

        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("This Parameter Set is not supported yet."),
            "the unsupported label is refused with the advertised message"
        );
        assert_eq!(app.tabs[i].scene.session.document, before, "nothing was authored");
        assert_eq!(
            app.tabs[i].history.undo_stack.len(),
            history,
            "the refusal is not an undo step"
        );
        assert!(
            app.tabs[i].pending_parameter_set_follow_up.is_none(),
            "no follow-up action is armed"
        );
        assert!(app.tabs[i].active_cmd.is_none(), "no prompt is installed");

        // A label the palette actually offers still starts its workflow.
        let _ = app.run_command_line("BPARAMETERSET Visibility Set");
        assert!(app.tabs[i].active_cmd.is_some());
    }
}


// Saving or opening another editor while the Test Block window is in front
// is refused with a specific message; closing the Test Block releases the
// guard.
mod test_block_persistence_refusal_tests {
    use super::super::*;
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;

    #[test]
    fn saving_while_a_test_block_is_open_is_refused_until_it_is_closed() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let source = app.active_tab;
        app.tabs[source].scene.define_block_raw(
            "PANEL",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let reference = app.tabs[source]
            .scene
            .session.document
            .add_entity(EntityType::Insert(Box::new(Insert::new("PANEL", Vector3::ZERO))))
            .unwrap();
        app.tabs[source].dirty = false;
        app.tabs[source].scene.select_entity(reference, true);
        let _ = app.run_command_line("BEDIT");
        assert!(app.tabs[source].active_block_edit_session().is_some());

        let result = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 3,0 2"}"#);
        assert_eq!(result["ok"], true, "{result}");
        app.finish_pending_history(source);
        assert!(app.block_edit_dirty(source));

        let _ = app.dispatch_command("BTESTBLOCK");
        let test = app.active_tab;
        assert_ne!(test, source, "the Test Block window is a separate tab");
        assert!(app.tabs[test].block_test.is_some());
        let before = app.tabs[test].scene.session.document.clone();

        let _ = app.run_command_line("BSAVE");

        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("Close Test Block before saving or opening another block editor."),
            "the save is refused while the Test Block window is open"
        );
        assert_eq!(
            app.tabs[test].scene.session.document, before,
            "the refused save changes nothing"
        );
        assert_eq!(app.active_tab, test, "the Test Block window stays in front");

        let _ = app.run_command_line("BEDIT_OPEN:PANEL");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("Close Test Block before saving or opening another block editor."),
            "opening another editor is refused too"
        );

        let _ = app.dispatch_command("BCLOSETESTBLOCK");
        assert!(app.tabs[source].block_test.is_none());
        assert_eq!(app.active_tab, source, "closing returns to the source drawing");
        assert!(app.block_edit_dirty(source), "the edit is still unsaved");

        let _ = app.dispatch_command("BSAVE");
        assert!(!app.block_edit_dirty(source), "saving works again");
        assert!(app.tabs[source].active_block_edit_session().is_some());
    }
}


// The wblock bridge op can shift the exported selection so its bounds minimum
// lands on the origin; that opt-in path had no test.
mod wblock_normalized_export_tests {
    use super::super::*;

    #[test]
    fn a_normalized_wblock_export_moves_the_selection_to_the_origin() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 10,10 20,20"}"#);
        let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
            ["entities"][0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();
        let doc = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
            .as_u64()
            .unwrap();

        let path = dir.path().join("ocs_wblock_norm.dxf");
        let _ = std::fs::remove_file(&path);
        let escaped = path.to_string_lossy().replace('\\', "\\\\");
        let result = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"wblock","request_id":"wb-norm","document_id":{doc},"path":"{escaped}","handles":["{handle}"],"normalize":true}}"#
        ));
        assert_eq!(result["ok"], true, "{}", result["error"]);

        let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{escaped}"}}"#));
        assert_eq!(opened["ok"], true, "{}", opened["error"]);
        let line = &app.automation_op(r#"{"op":"query","type":"Line"}"#)["entities"][0];
        let start = line["start"].as_array().unwrap();
        let end = line["end"].as_array().unwrap();
        assert_eq!(
            (
                start[0].as_f64().unwrap(),
                start[1].as_f64().unwrap(),
                end[0].as_f64().unwrap(),
                end[1].as_f64().unwrap()
            ),
            (0.0, 0.0, 10.0, 10.0),
            "the exported line's bounds minimum is now the origin: {line}"
        );
        drop(app);
    }
}


// Defining a block under a name that already exists asks for confirmation;
// only confirming replaces the definition's body.
mod block_redefinition_dialog_tests;


// The Attribute Definition dialog is exposed through the `attdef_dialog`
// action, but no test drives its fields and Ok end to end.
mod attdef_dialog_automation_tests;


// Bare ATTSYNC offers [?/Name/Select]; the Name path was never driven from
// the prompts - all existing coverage uses the inline `ATTSYNC <block>` form.
mod attsync_prompt_flow_tests;


// The dash form -OBJECTSCALE runs its own [Add/Delete/?] prompt session; its
// option and scale-listing prompts were not covered.
mod dash_objectscale_prompt_tests {
    use super::super::*;
    use crate::command::StepInput;

    #[test]
    fn dash_objectscale_lists_scales_from_the_option_prompt() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let _ = app.run_command_line("TEXT 0,0 2 0 hello");
        let _ = app.run_command_line("SELECTALL");
        let handle = app.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .next()
            .map(|(handle, _)| handle)
            .unwrap();

        let _ = app.run_command_line("-OBJECTSCALE");
        let command = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("the dash command gathers annotated objects first");
        assert_eq!(command.name(), "-OBJECTSCALE");
        assert!(command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()), "{}", command.prompt());
        let _ = app.feed_command(StepInput::SelectionComplete(vec![handle]));
        let _ = app.feed_command(StepInput::Enter);
        let command = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("the option prompt follows the selection");
        assert!(
            command.prompt().contains("Add") || command.prompt().contains("?"),
            "the option prompt offers the scale list: {:?}",
            command.prompt()
        );
        let _ = app.feed_command(StepInput::Text("?".into()));
        assert!(
            app.command_line.history_plain_text().contains("1:1")
                || app.command_line.history_plain_text().contains("scale"),
            "the listing shows the drawing's scales: {}",
            app.command_line.history_plain_text()
        );
        assert!(
            app.tabs[i].active_cmd.is_some(),
            "the ? listing keeps the option prompt open"
        );
        assert!(app.command_line.last_error.is_none());
    }
}


// A selected annotation object exposes an Annotative Yes/No row in
// Properties; picking Yes drives the per-object annotative toggle.
mod annotative_properties_row_tests {
    use super::super::*;
    use document::entities::MText;
    use document::types::Vector3;
    use document::EntityType;

    fn row(app: &OpenCADStudio) -> crate::scene::model::object::Property {
        app.tabs[app.active_tab]
            .properties
            .sections
            .iter()
            .flat_map(|section| &section.props)
            .find(|property| property.field == "annotative")
            .expect("the Annotative row is in Properties")
            .clone()
    }

    #[test]
    fn the_annotative_properties_choice_toggles_the_object() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handle = app.tabs[i].scene.add_entity(EntityType::MText(Box::new(
            MText::with_value("hello".to_string(), Vector3::ZERO),
        )));
        app.tabs[i].scene.select_entity(handle, true);
        app.tabs[i].selected_handle = Some(handle);
        app.refresh_properties();

        let before = row(&app);
        assert_eq!(before.label, "Annotative");
        assert!(
            matches!(&before.value, crate::scene::model::object::PropValue::Choice { selected, options } if selected == "No" && options.contains(&"Yes".to_string())),
            "the row offers Yes/No and starts at No: {:?}",
            before.value
        );

        let _ = app
            .set_property_value(before, &serde_json::json!("Yes"))
            .unwrap();
        app.finish_pending_history(i);

        let document::EntityType::MText(text) = app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
        else {
            panic!("the entity stays an MTEXT")
        };
        assert!(text.is_annotative, "the Properties choice toggled the object");

        app.refresh_properties();
        assert!(
            matches!(&row(&app).value, crate::scene::model::object::PropValue::Choice { selected, .. } if selected == "Yes"),
            "the row reads back the new state"
        );
    }
}


// The ANNOALLVISIBLE command toggles the scene's per-layout annotation
// visibility; its observable effect on an offscale annotative object had no
// command-line test.
mod annotation_visibility_command_tests {
    use super::super::*;
    use document::entities::Text;
    use document::objects::Scale;
    use document::EntityType;

    #[test]
    fn annoallvisible_hides_and_shows_an_offscale_annotative_object() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let at_50 = crate::scene::annotative::ensure_scale_object(
            &mut app.tabs[i].scene.session.document,
            &Scale::new("1:50", 1.0, 50.0),
        );
        let current = crate::scene::annotative::ensure_scale_object(
            &mut app.tabs[i].scene.session.document,
            &Scale::new("1:1", 1.0, 1.0),
        );
        let handle = app.tabs[i].scene.add_entity(EntityType::Text(Box::new(Text::new())));
        assert!(crate::scene::annotative::create_annotation_context(
            &mut app.tabs[i].scene.session.document,
            handle,
            at_50
        ));

        let offscale = |app: &OpenCADStudio| {
            let doc = &app.tabs[i].scene.session.document;
            let common = doc.get_entity(handle).unwrap().common();
            crate::scene::annotative::annotative_offscale_for(
                doc,
                common,
                Some(current),
                app.tabs[i].scene.annotation_all_visible(),
            )
        };

        assert!(!offscale(&app), "all objects show by default in Model");
        let _ = app.run_command_line("ANNOALLVISIBLE 0");
        assert!(!app.tabs[i].scene.annotation_all_visible());
        assert!(offscale(&app), "the toggle hides the offscale object");
        assert!(app.tabs[i].dirty, "the toggle marks the drawing dirty");

        let _ = app.run_command_line("ANNOALLVISIBLE 1");
        assert!(app.tabs[i].scene.annotation_all_visible());
        assert!(!offscale(&app), "the object shows again");
    }
}


// An annotative block definition carries its flag through the BLOCK dialog
// into the file, and a placed reference reports the same state in Properties.
mod annotative_block_end_to_end_tests {
    use crate::ui::window::block_definition::BlockDefMsg;
    use super::super::*;
    use crate::app::Message;
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;

    #[test]
    fn an_annotative_block_definition_marks_its_reference_annotative() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = app.tabs[i].scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(10.0, 0.0, 0.0),
        )));
        app.tabs[i].scene.select_entity(line, true);

        let _ = app.run_command_line("BLOCK");
        let _ = app.update(Message::BlockDef(BlockDefMsg::Name("ANNOBLOCK".into())));
        let _ = app.update(Message::BlockDef(BlockDefMsg::Annotative(true)));
        let _ = app.update(Message::BlockDef(BlockDefMsg::Apply));

        assert!(app.block_dialogs.block_definition.is_none(), "the dialog applied");
        assert!(
            crate::scene::annotative::block_is_annotative(
                &app.tabs[i].scene.session.document,
                "ANNOBLOCK"
            ),
            "the Annotative checkbox marked the definition"
        );

        let reference = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "ANNOBLOCK",
            Vector3::new(5.0, 5.0, 0.0),
        ))));
        app.tabs[i].scene.select_entity(reference, true);
        app.tabs[i].selected_handle = Some(reference);
        app.refresh_properties();

        let row = app.tabs[i]
            .properties
            .sections
            .iter()
            .flat_map(|section| &section.props)
            .find(|property| property.field == "annotative")
            .expect("the reference offers an Annotative row");
        let shown = match &row.value {
            crate::scene::model::object::PropValue::Choice { selected, .. } => selected.clone(),
            crate::scene::model::object::PropValue::ReadOnly(value) => value.clone(),
            other => panic!("unexpected Annotative row: {other:?}"),
        };
        assert_eq!(shown, "Yes", "the reference is annotative through its definition");
    }
}


// The -TABLE command-line form asks for columns, rows and an insertion point
// before placing a native table entity; no test drove that flow.
mod table_command_line_creation_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::EntityType;
    use glam::DVec3;

    #[test]
    fn dash_table_places_a_native_table_from_its_prompts() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let _ = app.run_command_line("-TABLE");
        let command = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("-TABLE stays active to ask for columns");
        assert_eq!(command.name(), "-TABLE");
        assert!(command.prompt().contains("number of columns"), "{}", command.prompt());

        let _ = app.feed_command(StepInput::Text("3".into()));
        assert!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("rows follow the columns")
                .prompt()
                .contains("number of rows")
        );
        let _ = app.feed_command(StepInput::Text("2".into()));
        let _ = app.feed_command(StepInput::Point(DVec3::new(5.0, 7.0, 0.0)));

        assert!(app.tabs[i].active_cmd.is_none(), "the point places the table");
        assert!(app.command_line.last_error.is_none());
        let table = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                EntityType::Table(table) => Some(table.clone()),
                _ => None,
            })
            .expect("a native table entity was created");
        assert_eq!(table.columns.len(), 3, "the typed column count was used");
        assert_eq!(
            table.rows.len(),
            4,
            "two typed data rows plus the title and header rows"
        );
        assert_eq!(
            (table.insertion_point.x, table.insertion_point.y),
            (5.0, 7.0),
            "the table is placed at the typed point"
        );
    }
}


// The DATALINK command's scriptable form reads a CSV from a typed path and
// places a linked table; that path had no test.
mod datalink_csv_command_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::EntityType;
    use glam::DVec3;

    #[test]
    fn datalink_reads_a_csv_and_registers_a_linked_table() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let path = dir.path().join("ocs_datalink.csv");
        std::fs::write(&path, "NAME,QTY\nBolt,12\nNut,30\n").unwrap();
        let escaped = path.to_string_lossy().replace('\\', "/");
        let task = app.run_command_line(&format!("DATALINK {escaped}"));
        app.drive_headless_task(task).expect("the read task");
        let _ = app.feed_command(StepInput::Point(DVec3::new(10.0, 10.0, 0.0)));

        assert!(app.command_line.last_error.is_none());
        let doc = &app.tabs[i].scene.session.document;
        let links = crate::app::annotation_data::data_link_entries(doc);
        assert_eq!(
            links.len(),
            1,
            "one persistent link was registered: {}",
            app.command_line.history_plain_text()
        );
        let mut table = None;
        for entity in doc.entities() {
            if let EntityType::Table(candidate) = entity {
                if (0..candidate.rows.len()).any(|row| {
                    (0..candidate.columns.len()).any(|column| {
                        candidate
                            .cell(row, column)
                            .is_some_and(|cell| cell.has_linked_data)
                    })
                })
                {
                    table = Some(candidate.clone());
                }
            }
        }
        let table = table.expect("a table linked to the CSV was placed");
        let texts: Vec<_> = (0..table.rows.len())
            .flat_map(|row| (0..table.columns.len()).map(move |column| (row, column)))
            .filter_map(|(row, column)| table.cell_text(row, column))
            .map(str::to_string)
            .collect();
        assert!(
            texts.iter().any(|text| text.contains("Bolt")),
            "the CSV rows reached the table: {texts:?}"
        );
        drop(app);
        let _ = std::fs::remove_file(&path);
    }
}


// A table cell can hold a block; the Table Cell Block window's automation
// fields drive that path, but no test covered the action + Ok round.
mod table_cell_block_dialog_tests;


mod viewport_properties_tests;


// VPCLIP's polygonal boundary flow had no test: pick the viewport, choose
// Polygonal, draw a closed shape and check the viewport is clipped to it.
mod vpclip_polygonal_tests;


// PLOTSTYLE's STATUS/CLEAR forms expose the loaded plot style table; no
// command-surface test covered them.
mod plotstyle_command_tests {
    use crate::ui::window::plot::PlotMsg;
    use super::super::*;
    use crate::app::Message;
    use crate::io::plot_style::PickedPlotStyle;
    use document::plot_style::{PlotStyleEntry, PlotStyleTable};

    #[test]
    fn plotstyle_status_reports_the_loaded_table_and_clear_removes_it() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let layout = app.tabs[i].scene.session.current_layout.clone();
        let mut table = PlotStyleTable::identity("review.ctb".to_string());
        table.named_entries.insert(
            "Normal".into(),
            PlotStyleEntry {
                name: "Normal".into(),
                color: Some([255, 0, 0]),
                ..Default::default()
            },
        );
        let picked = PickedPlotStyle::from_bytes(
            "review.ctb".into(),
            table.to_bytes().unwrap(),
        )
        .unwrap();
        let _ = app.update(Message::Plot(PlotMsg::StyleLoaded(
            app.tabs[i].id,
            layout.clone(),
            Ok(Some(Box::new(picked))),
        )));

        let _ = app.run_command_line("PLOTSTYLE STATUS");
        let text = app.command_line.history_plain_text();
        assert!(
            text.contains("Plot style: review.ctb"),
            "STATUS reports the active table: {text}"
        );
        assert!(app.plot_style_panel.active_plot_style.is_some());

        let clear = app.run_command_line("PLOTSTYLE CLEAR");
        app.drive_headless_task(clear).unwrap();
        assert!(app.plot_style_panel.active_plot_style.is_none(), "CLEAR removes the table");
        let _ = app.run_command_line("PLOTSTYLE STATUS");
        assert!(
            app.command_line.history_plain_text().contains("No plot style table loaded."),
            "STATUS now reports no table"
        );
    }
}


// The External References palette's selection + operation path has no test:
// opening the panel, selecting a row and detaching it must change the drawing.
mod xref_palette_op_tests {
    use crate::ui::window::xref_manager::XrefMsg;
    use super::super::*;
    use crate::app::Message;
    use crate::ui::window::xref_manager::{XrefPaletteOp, XrefRowId};
    use document::tables::BlockRecord;

    #[test]
    fn the_xref_palette_detaches_the_selected_reference() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut block = BlockRecord::new("PLAN");
        block.flags.is_xref = true;
        block.xref_path = "plans/plan.dwg".to_string();
        block.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.block_records.add(block).unwrap();

        let _ = app.run_command_line("EXTERNALREFERENCES");
        assert!(app.panels_shown.show_external_references, "the panel opened");
        let row = app
            .xref_ui.xref_manager
            .entries
            .iter()
            .find(|entry| entry.name == "PLAN")
            .expect("the palette lists the xref")
            .clone();
        let id = XrefRowId::of(row.key, &row.saved_path);
        let _ = app.update(Message::Xref(XrefMsg::ManagerSelect(id)));

        let _ = app.update(Message::Xref(XrefMsg::ManagerOp(XrefPaletteOp::Detach)));

        assert!(
            app.tabs[i].scene.session.document.block_records.get("PLAN").is_none(),
            "the palette op detached the reference"
        );
        assert!(
            app.command_line.history_plain_text().contains("DETACH")
                || app.command_line.history_plain_text().contains("detach"),
            "the palette op reported what it did: {}",
            app.command_line.history_plain_text()
        );
    }
}


// The xref path-type conversion is exposed through the control protocol's
// xref_set_path op; that surface had no test.
mod xref_pathtype_control_tests;


// XREF's Overlay option changes an existing reference's semantics; that
// success path had no test (only the image-refusal path was covered).
mod xref_overlay_option_tests {
    use super::super::*;
    use document::tables::BlockRecord;

    #[test]
    fn xref_overlay_option_flips_an_attached_reference_to_overlay() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut block = BlockRecord::new("PLAN");
        block.flags.is_xref = true;
        block.xref_path = "plan.dwg".to_string();
        block.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.block_records.add(block).unwrap();

        let _ = app.run_command_line("XREF Overlay PLAN");

        let record = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PLAN")
            .unwrap();
        assert!(
            record.flags.is_xref_overlay && !record.flags.is_xref,
            "the reference is now an overlay: {:?}",
            record.flags
        );
        assert!(
            app.command_line.history_plain_text().contains("set to Overlay"),
            "the conversion is reported: {}",
            app.command_line.history_plain_text()
        );

        // An overlay stays an overlay when the command is repeated.
        let _ = app.run_command_line("XREF Attach PLAN");
        let record = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PLAN")
            .unwrap();
        assert!(
            !record.flags.is_xref && record.flags.is_xref_overlay,
            "the simple Attach-on-name path does not silently re-attach an overlay"
        );
    }
}


// The CLIP command's boundary workflow on a drawing-space reference had no
// test (XCLIP was only covered inside the block editor).
mod clip_boundary_workflow_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::entities::{Insert, Line};
    use document::types::Vector3;
    use document::EntityType;
    use glam::DVec3;

    #[test]
    fn clip_adds_a_rectangular_boundary_to_a_placed_reference() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "VALVE",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let insert = app.tabs[i]
            .scene
            .add_entity(EntityType::Insert(Box::new(Insert::new("VALVE", Vector3::ZERO))));

        let _ = app.run_command_line("CLIP");
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("CLIP asks which object to clip")
                .prompt(),
            "Select Object to clip:"
        );
        let _ = app.feed_command(StepInput::EntityPick(insert, DVec3::ZERO));
        let _ = app.feed_command(StepInput::Text("N".into()));
        let _ = app.feed_command(StepInput::Text("R".into()));
        let _ = app.feed_command(StepInput::Point(DVec3::new(1.0, 1.0, 0.0)));
        let _ = app.feed_command(StepInput::Point(DVec3::new(8.0, 7.0, 0.0)));

        assert!(
            app.tabs[i].active_cmd.is_none(),
            "the boundary completes CLIP"
        );
        assert!(app.command_line.last_error.is_none());
        assert!(
            crate::scene::pick::xclip::filter_handle(
                &app.tabs[i].scene.session.document,
                insert
            )
            .is_some(),
            "the reference now carries a clip filter"
        );
        assert!(
            app.tabs[i].scene.session.document.get_entity(insert).is_some(),
            "the reference itself stays in the drawing"
        );
    }
}


// Bare REFCLOSE (with its Save/Discard option prompt) had no test; the
// internal REFCLOSE_SAVE/REFCLOSE_DISCARD forms were covered.
mod refclose_command_tests;


// The UNDERLAY command edits selected PDF/DGN underlays; no test drove
// its property options from the command line.
mod underlay_command_tests {
    use super::super::*;
    use document::entities::{Underlay, UnderlayDisplayFlags, UnderlayType};
    use document::EntityType;

    #[test]
    fn underlay_command_edits_the_selected_underlay() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handle = app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Underlay(Box::new(Underlay::new(UnderlayType::Pdf))))
            .unwrap();
        app.tabs[i].scene.select_entity(handle, true);

        for command in [
            "UNDERLAY FADE 50",
            "UNDERLAY CONTRAST 70",
            "UNDERLAY MONO ON",
            "UNDERLAY CLIP ON",
            "UNDERLAY OFF",
        ] {
            let _ = app.run_command_line(command);
            assert!(app.command_line.last_error.is_none(), "{command}");
        }

        let document::EntityType::Underlay(underlay) =
            app.tabs[i].scene.session.document.get_entity(handle).unwrap()
        else {
            panic!("the underlay remains an Underlay")
        };
        assert_eq!(underlay.fade, 50, "the fade was set");
        assert_eq!(underlay.contrast, 70, "the contrast was set");
        assert!(
            underlay.flags.contains(UnderlayDisplayFlags::MONOCHROME),
            "monochrome was switched on"
        );
        assert!(
            underlay.flags.contains(UnderlayDisplayFlags::CLIPPING),
            "clipping was switched on"
        );
        assert!(!underlay.is_on(), "the underlay was switched off");
    }
}


// The Properties panel switches its rows to the selected entity's type: a
// Table gets table-only rows that a Line does not.
mod entity_specific_properties_tests;


// A quoted 'QSELECT can run transparently inside a command that is asking for
// objects; that hand-back path had no test.
mod transparent_qselect_tests {
    use crate::app::update::qselect::QSelectMsg;
    use super::super::*;
    use crate::app::Message;
    use document::EntityType;

    #[test]
    fn transparent_qselect_hands_its_matches_back_to_the_running_command() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let _ = app.run_command_line("LINE 0,0 10,0");
        let _ = app.run_command_line("CIRCLE 20,20 5");
        let line = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| matches!(entity, EntityType::Line(_)).then(|| entity.common().handle))
            .unwrap();
        let circle = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| matches!(entity, EntityType::Circle(_)).then(|| entity.common().handle))
            .unwrap();

        let _ = app.run_command_line("MOVE");
        assert!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())),
            "MOVE is asking for objects"
        );
        let _ = app.run_command_line("'QSELECT");
        assert!(app.dialogs.qselect.is_some(), "Quick Select opened transparently");
        assert!(app.selection_ui.transparent_select.is_some(), "MOVE was parked");

        let _ = app.update(Message::QSelect(QSelectMsg::SetType(Some("Circle".into()))));
        let task = app.update(Message::QSelect(QSelectMsg::Apply));
        app.drive_headless_task(task).unwrap();

        assert!(app.dialogs.qselect.is_none(), "Quick Select closed");
        assert!(app.selection_ui.transparent_select.is_none(), "the parked command resumed");
        assert!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())
                    && command.prompt().starts_with("MOVE")),
            "the parent MOVE command is back at its object prompt: {:?}",
            app.tabs[i]
                .active_cmd
                .as_ref()
                .map(|command| (command.name(), command.prompt()))
        );
        let selected: Vec<_> = app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        assert!(selected.contains(&circle) && !selected.contains(&line), "only the circle was handed back: {selected:?}");
    }
}


// A converted dimensional constraint exposes Constraint Form and Reference
// rows in Properties; driving them had no test.
mod dimensional_constraint_properties_tests;

#[test]
fn plugin_command_text_input_routes_single_token_free_text_and_enter() {
    use ocs_plugin_api::host::{CommandStep, HostApi, InteractiveCommand, InteractiveInputKind};
    use std::sync::{Arc, Mutex};

    struct MockTextCmd {
        step: u8,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl InteractiveCommand for MockTextCmd {
        fn prompt(&self) -> String {
            match self.step {
                0 => "Enter count:".into(),
                _ => "Enter label:".into(),
            }
        }
        fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
            CommandStep::NeedPoint
        }
        fn input_kind(&self) -> InteractiveInputKind {
            match self.step {
                0 => InteractiveInputKind::SingleToken,
                _ => InteractiveInputKind::FreeText,
            }
        }
        fn on_text_input(&mut self, text: &str) -> CommandStep {
            self.seen.lock().unwrap().push(format!("text:{text}"));
            self.step += 1;
            CommandStep::NeedPoint
        }
        fn on_enter(&mut self) -> CommandStep {
            self.seen.lock().unwrap().push("enter".into());
            CommandStep::Done
        }
    }

    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut app = crate::app::OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    {
        let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
        host.start_interactive(Box::new(MockTextCmd {
            step: 0,
            seen: Arc::clone(&seen),
        }));
    }
    app.sync_dyn_fields();
    assert!(app.plugins.plugin_dialog_state.is_none());
    assert!(app.tabs[i].dyn_fields.is_empty());

    let _ = app.update(crate::app::Message::CommandInput("42".into()));
    let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert!(app.tabs[i].active_cmd.is_some());
    assert!(app.plugins.plugin_dialog_state.is_none());

    let _ = app.update(crate::app::Message::CommandInput("Hello World".into()));
    assert_eq!(app.command_line.input, "Hello World");
    let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert!(app.tabs[i].active_cmd.is_some());
    assert!(app.plugins.plugin_dialog_state.is_none());

    let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert!(app.tabs[i].active_cmd.is_none());
    assert_eq!(
        *seen.lock().unwrap(),
        vec!["text:42", "text:Hello World", "enter"]
    );
}

// ADDSELECTED on a block reference starts a pre-seeded INSERT of the same
// definition instead of refusing the entity type (issue #239 parity).
mod add_selected_insert_tests;


// DRAFTINGSETTINGS is the canonical AutoCAD command name for the drafting
// settings window; it opens the same surface as DSETTINGS.
mod drafting_settings_command_tests {
    use super::super::*;
    use crate::app::Message;

    #[test]
    fn drafting_settings_opens_the_settings_popup() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let task = app.dispatch_command("DRAFTINGSETTINGS");
        app.drive_headless_task(task).unwrap();
        assert!(
            app.command_line.last_error.is_none(),
            "{:?}",
            app.command_line.last_error
        );
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::DraftingSettings),
            "the drafting settings window opened"
        );
        let task = app.update(Message::CloseModal);
        app.drive_headless_task(task).unwrap();
    }
}


// -HATCH resolves to the same scriptable HATCH command the ribbon uses.
mod dash_hatch_alias_tests;



// -TEXT resolves to the interactive TEXT command, which accepts command-line
// which already accept corner points and text from the command line.
mod dash_text_alias_tests {
    use super::super::*;

    #[test]
    fn dash_text_starts_the_text_command() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let (cmd, prompt) = ("-TEXT", "TEXT");
        app.tabs[app.active_tab].active_cmd = None;
        let task = app.dispatch_command(cmd);
        app.drive_headless_task(task).unwrap();
        assert!(app.command_line.last_error.is_none(), "{cmd}");
        let active = app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .unwrap_or_else(|| panic!("{cmd} did not start a command"));
        assert!(active.prompt().contains(prompt), "{cmd}: {}", active.prompt());
    }
}

// An edit that splits an object keeps the object: its handle, and with it its
// groups, dimensions and hatches.
mod edits_keep_the_object_tests;

#[cfg(test)]
mod impossible_value_tests;

#[cfg(test)]
mod dialog_verb_line_tests;

#[cfg(test)]
mod derived_object_appearance_tests;

mod gathered_selection_tests {
    use super::super::*;

    fn two_circles() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in ["CIRCLE 0,0 5", "CIRCLE 30,0 5"] {
            let _ = app.run_command_line(line);
        }
        app
    }

    fn selected(app: &OpenCADStudio) -> usize {
        app.tabs[app.active_tab].scene.session.selection_set.selected.len()
    }

    // The set a command asked for is its own: the next command must not find it.
    #[test]
    fn a_command_that_asked_for_its_objects_leaves_none_selected() {
        for line in [
            "LIST L \"\"",
            "CHPROP L \"\" C 1",
            "DRAWORDER L \"\" F",
            "SETBYLAYER L \"\" Y Y",
            "REVERSE L \"\"",
            "FLATTEN L \"\"",
            "COPYCLIP L \"\"",
            "HYPERLINK L \"\" https://example.com",
        ] {
            let mut app = two_circles();
            let _ = app.run_command_line(line);
            assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{line}");
            assert_eq!(selected(&app), 0, "{line}");
        }
    }

    #[test]
    fn the_next_command_works_on_the_object_it_is_given() {
        let mut app = two_circles();
        let _ = app.run_command_line("LIST L \"\"");
        let _ = app.run_command_line("ERASE 5,0 \"\"");
        let i = app.active_tab;
        let left: Vec<f64> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Circle(c) => Some(c.center.x),
                _ => None,
            })
            .collect();
        assert_eq!(left, [30.0], "{}", app.command_line.history_plain_text());
        // Previous still brings the last set back.
        let _ = app.run_command_line("LIST ALL \"\"");
        let _ = app.run_command_line("ERASE P \"\"");
        assert_eq!(app.tabs[i].scene.session.document.entities().count(), 0);
    }

    #[test]
    fn select_leaves_its_objects_selected() {
        let mut app = two_circles();
        let _ = app.run_command_line("SELECT ALL \"\"");
        assert_eq!(selected(&app), 2);
        // A set selected before the command stays as it was.
        let _ = app.run_command_line("LIST");
        assert_eq!(selected(&app), 2);
    }
}

#[cfg(test)]
mod box_corner_height_tests {
    use super::super::*;

    fn box_bounds(line: &str) -> Option<[f64; 6]> {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line(line);
        let found = app.automation_op(r#"{"op":"query","detail":"full"}"#);
        let bounds = &found["entities"].as_array().expect("entities").first()?["bounds"];
        let value = |end: &str, k: usize| (bounds[end][k].as_f64().unwrap() * 1000.0).round() / 1000.0;
        Some([
            value("min", 0),
            value("min", 1),
            value("min", 2),
            value("max", 0),
            value("max", 1),
            value("max", 2),
        ])
    }

    #[test]
    fn two_corners_at_different_heights_span_the_box() {
        assert_eq!(box_bounds("BOX 0,0,0 10,8,5"), Some([0.0, 0.0, 0.0, 10.0, 8.0, 5.0]));
        assert_eq!(box_bounds("BOX 0,0,0 10,8,-5"), Some([0.0, 0.0, -5.0, 10.0, 8.0, 0.0]));
    }

    #[test]
    fn corners_at_one_height_still_ask_for_the_height() {
        assert_eq!(box_bounds("BOX 0,0 10,8 5"), Some([0.0, 0.0, 0.0, 10.0, 8.0, 5.0]));
        assert_eq!(box_bounds("BOX 0,0,2 10,8,2 5"), Some([0.0, 0.0, 2.0, 10.0, 8.0, 7.0]));
    }
}

#[cfg(test)]
mod array_base_point_tests {
    use super::super::*;

    #[test]
    fn the_base_point_of_a_rectangular_array_is_asked_for_and_reads_as_a_point() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("CIRCLE 5,5 1");
        let i = app.active_tab;
        let circle = app.tabs[i].scene.session.document.entities().next().unwrap().common().handle;
        app.tabs[i].scene.select_entity(circle, true);
        let task = app.dispatch_command("ARRAYRECT");
        app.drive_headless_task(task).unwrap();
        let prompt = |app: &OpenCADStudio| app.tabs[i].active_cmd.as_ref().expect("still asking").prompt();
        let rows = prompt(&app);

        let _ = app.feed_active_cmd("B");
        assert!(prompt(&app).contains("base point"), "{}", prompt(&app));
        let _ = app.feed_command(StepInput::Enter);
        assert_eq!(prompt(&app), rows, "Enter goes back to the row count");

        // A point, not a list of plain numbers: feet and inches are read too.
        let _ = app.feed_active_cmd("B");
        let _ = app.feed_active_cmd("1',2'");
        assert_eq!(prompt(&app), rows);
        for value in ["2", "2", "10", "10"] {
            let _ = app.feed_active_cmd(value);
        }
        assert!(app.tabs[i].active_cmd.is_none(), "{}", app.command_line.history_plain_text());
    }
}

#[cfg(test)]
mod typed_point_picks_drawn_objects_tests;
