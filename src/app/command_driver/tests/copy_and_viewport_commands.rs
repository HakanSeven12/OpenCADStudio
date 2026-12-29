
#[cfg(test)]
mod copy_and_viewport_commands {
    use crate::app::OpenCADStudio;


    /// MATCHPROP onto the layout's own sheet viewport changes nothing: the
    /// sheet keeps its scale and view, no undo step is kept, the command line
    /// says why and the refused pick does not stay selected.
    #[test]
    fn matchprop_leaves_the_sheet_viewport_alone() {
        let mut app = new_app();
        let (sheet, viewport) = sheet_and_viewport(&mut app, 1, 2);
        let i = app.active_tab;
        app.tabs[i].scene.select_entity(sheet, true);
        app.finish_pending_history(i);
        app.tabs[i].dirty = false;
        let before = (vp(&app, sheet).custom_scale, vp(&app, sheet).view_height);
        let undo_before = app.tabs[i].history.undo_stack.len();

        let _ = app.handle_match_properties(vec![sheet], viewport);
        app.finish_pending_history(i);

        assert_eq!(
            (vp(&app, sheet).custom_scale, vp(&app, sheet).view_height),
            before,
            "the sheet viewport keeps its scale and view"
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before, "no undo step is kept");
        assert!(!app.tabs[i].dirty, "the drawing stays unchanged");
        assert!(out(&app).contains("No editable objects selected."), "{}", out(&app));
        assert!(
            app.tabs[i].scene.session.selection_set.selected.is_empty(),
            "the refused pick does not stay selected"
        );
    }


    const OVERRIDES: [document::objects::KnownXRecordKind; 4] = {
        use document::objects::KnownXRecordKind as Kind;
        [
            Kind::LayerViewportColorOverride,
            Kind::LayerViewportLinetypeOverride,
            Kind::LayerViewportLineweightOverride,
            Kind::LayerViewportAlphaOverride,
        ]
    };

    /// Layer 0 of `viewport` gets an override of every kind; they are returned.
    fn override_layer_zero(
        app: &mut OpenCADStudio,
        viewport: document::Handle,
        color: i32,
    ) -> Vec<document::objects::XRecordValue> {
        use document::objects::XRecordValue as Value;
        let document = &mut app.tabs[app.active_tab].scene.session.document;
        let layer = document.layers.get("0").unwrap().handle;
        let linetype = document.line_types.get("Continuous").unwrap().handle;
        let values = [
            Value::Int32(color),
            Value::Handle(linetype),
            Value::Int32(50),
            Value::Int32(0x0200_0080),
        ];
        for (kind, value) in OVERRIDES.into_iter().zip(&values) {
            assert!(document.set_layer_viewport_override(layer, kind, viewport, value.clone()));
        }
        values.into()
    }

    /// The overrides `viewport` has on layer 0.
    fn overrides(
        app: &OpenCADStudio,
        viewport: document::Handle,
    ) -> Vec<document::objects::XRecordValue> {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let layer = document.layers.get("0").unwrap().handle;
        OVERRIDES
            .into_iter()
            .flat_map(|kind| document.layer_viewport_overrides(layer, kind))
            .filter(|(handle, _)| *handle == viewport)
            .map(|(_, value)| value)
            .collect()
    }

    /// What `viewport` has of its own on the layers: `layer value`, with a
    /// frozen layer as `layer frozen` and a linetype by its name.
    fn look(document: &document::Document, viewport: document::Handle) -> Vec<String> {
        use document::objects::XRecordValue as Value;
        let Some(document::EntityType::Viewport(shown)) = document.get_entity(viewport) else {
            return Vec::new();
        };
        let layer_name = |handle| {
            let mut layers = document.layers.iter();
            let layer = layers.find(|layer| layer.handle == handle);
            layer.map_or("no layer".into(), |layer| layer.name.to_uppercase())
        };
        let frozen = shown.frozen_layers.iter();
        let mut found: Vec<String> = frozen
            .map(|layer| format!("{} frozen", layer_name(*layer)))
            .collect();
        for layer in document.layers.iter() {
            for kind in OVERRIDES {
                for (handle, value) in document.layer_viewport_overrides(layer.handle, kind) {
                    if handle != viewport {
                        continue;
                    }
                    let value = match value {
                        Value::Int32(value) => value.to_string(),
                        Value::Handle(handle) => document
                            .line_types
                            .iter()
                            .find(|linetype| linetype.handle == handle)
                            .map_or("no linetype".into(), |linetype| linetype.name.clone()),
                        other => format!("{other:?}"),
                    };
                    found.push(format!("{} {value}", layer_name(layer.handle)));
                }
            }
        }
        found.sort();
        found
    }

    /// Freezes the new layers HIDDEN and ONLY HERE in `viewport`, and gives it
    /// overrides on them and on layer 0, one with the new linetype FENCE.
    fn give_look(app: &mut OpenCADStudio, viewport: document::Handle) -> [document::Handle; 2] {
        use document::objects::{KnownXRecordKind as Kind, XRecordValue as Value};
        let layers = ["HIDDEN", "ONLY HERE"].map(|name| add_layer(app, name));
        let document = &mut app.tabs[app.active_tab].scene.session.document;
        if let Some(document::EntityType::Viewport(viewport)) = document.get_entity_mut(viewport) {
            viewport.frozen_layers = layers.to_vec();
        }
        let mut fence = document::tables::LineType::new("FENCE");
        fence.handle = document.allocate_handle();
        let linetype = fence.handle;
        document.line_types.add(fence).unwrap();
        for (layer, kind, value) in [
            (
                "0",
                Kind::LayerViewportLinetypeOverride,
                Value::Handle(linetype),
            ),
            ("HIDDEN", Kind::LayerViewportColorOverride, Value::Int32(8)),
            (
                "HIDDEN",
                Kind::LayerViewportLineweightOverride,
                Value::Int32(50),
            ),
            ("HIDDEN", Kind::LayerViewportAlphaOverride, Value::Int32(77)),
            (
                "ONLY HERE",
                Kind::LayerViewportColorOverride,
                Value::Int32(9),
            ),
        ] {
            let layer = document.layers.get(layer).unwrap().handle;
            assert!(document.set_layer_viewport_override(layer, kind, viewport, value));
        }
        layers
    }

    /// The look of [`give_look`] in a drawing without the layer ONLY HERE.
    const LOOK: [&str; 5] = [
        "0 FENCE",
        "HIDDEN 50",
        "HIDDEN 77",
        "HIDDEN 8",
        "HIDDEN frozen",
    ];

    /// The viewports of `document` that `before` does not have.
    fn added_viewports(
        document: &document::Document,
        before: &[document::Handle],
    ) -> Vec<document::Handle> {
        document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Viewport(_)))
            .map(|entity| entity.common().handle)
            .filter(|handle| !before.contains(handle))
            .collect()
    }

    /// A new layer `name` in the open drawing.
    fn add_layer(app: &mut OpenCADStudio, name: &str) -> document::Handle {
        let document = &mut app.tabs[app.active_tab].scene.session.document;
        let mut layer = document::tables::Layer::new(name);
        layer.handle = document.allocate_handle();
        let handle = layer.handle;
        document.layers.add(layer).unwrap();
        handle
    }

    /// The viewports of the open layout that `before` does not have.
    fn new_viewports(app: &OpenCADStudio, before: &[document::Handle]) -> Vec<document::Handle> {
        layout_viewport_handles(app)
            .into_iter()
            .filter(|handle| !before.contains(handle))
            .collect()
    }

    /// COPY gives the new viewport the colours, linetypes, lineweights and
    /// transparency its source has on the layers; UNDO takes them away.
    #[test]
    fn copy_keeps_the_layer_overrides_of_a_viewport() {
        let mut app = new_app();
        let (_, viewport) = sheet_and_viewport(&mut app, 1, 2);
        let i = app.active_tab;
        let values = override_layer_zero(&mut app, viewport, 8);
        let before = layout_viewport_handles(&app);
        app.tabs[i].scene.select_entity(viewport, true);

        let _ = app.run_command_line("COPY 0,0 300,0 ");

        let copies = new_viewports(&app, &before);
        assert_eq!(copies.len(), 1, "{}", out(&app));
        assert_eq!(overrides(&app, copies[0]), values);
        assert_eq!(
            overrides(&app, viewport),
            values,
            "the source keeps its own"
        );
        app.finish_pending_history(i);
        let _ = app.run_command_line("U");
        assert_eq!(layout_viewport_handles(&app), before, "{}", out(&app));
        assert!(
            overrides(&app, copies[0]).is_empty(),
            "UNDO leaves nothing of the copy"
        );
        assert_eq!(overrides(&app, viewport), values);
        let _ = app.run_command_line("REDO");
        assert_eq!(overrides(&app, copies[0]), values, "REDO brings them back");
    }

    /// A viewport pasted into its own drawing keeps its overrides.
    #[test]
    fn paste_keeps_the_layer_overrides_of_a_viewport_in_its_own_drawing() {
        let mut app = new_app();
        let (_, viewport) = sheet_and_viewport(&mut app, 1, 2);
        let i = app.active_tab;
        let values = override_layer_zero(&mut app, viewport, 8);
        let before = layout_viewport_handles(&app);
        app.copy_entities_to_clipboard(i, &[viewport], glam::DVec3::ZERO);

        app.finalize_paste(i, None);
        let copies = new_viewports(&app, &before);
        assert_eq!(copies.len(), 1);
        assert_eq!(overrides(&app, copies[0]), values);
    }

    /// Every way into another drawing takes what a viewport freezes and
    /// overrides along by name: the handles of its own drawing are other
    /// objects there, or none. A layer the other drawing lacks is left out.
    #[test]
    fn a_viewport_keeps_its_look_in_another_drawing() {
        let mut app = new_app();
        let (_, viewport) = sheet_and_viewport(&mut app, 1, 2);
        let source = app.active_tab;
        let layers = give_look(&mut app, viewport);
        app.copy_entities_to_clipboard(source, &[viewport], glam::DVec3::ZERO);
        let own = app.finalize_paste(source, None);
        let from = app.tabs[source].scene.session.document.clone();
        let all = look(&from, viewport);
        assert_eq!(all.len(), LOOK.len() + 2);
        assert_eq!(look(&from, own[0]), all, "its own drawing");

        app.tabs
            .push(crate::app::tab_document::DocumentTab::new_drawing(99));
        let target = app.tabs.len() - 1;
        app.active_tab = target;
        // Every handle that the source uses for a frozen layer is another
        // layer here.
        loop {
            let next = app.tabs[target].scene.session.document.next_handle();
            if next > layers[1].value() {
                break;
            }
            add_layer(&mut app, &format!("OTHER {next}"));
        }
        add_layer(&mut app, "Hidden");

        let document = |app: &OpenCADStudio| app.tabs[target].scene.session.document.clone();
        let before = added_viewports(&document(&app), &[]);
        app.handle_paste_clipboard(glam::DVec3::ZERO);
        app.finish_pending_history(target);
        let pasted = added_viewports(&document(&app), &before);
        assert_eq!(pasted.len(), 1);
        assert_eq!(look(&document(&app), pasted[0]), LOOK, "paste");
        let _ = app.run_command_line("U");
        assert_eq!(added_viewports(&document(&app), &before), []);
        let hidden = document(&app).layers.get("HIDDEN").unwrap().handle;
        for kind in OVERRIDES {
            let left = document(&app).layer_viewport_overrides(hidden, kind);
            assert!(left.is_empty(), "UNDO leaves nothing: {left:?}");
        }
        let _ = app.run_command_line("REDO");
        assert_eq!(look(&document(&app), pasted[0]), LOOK, "REDO");

        let before = added_viewports(&document(&app), &[]);
        let id = app.tabs[target].id;
        app.active_tab = source;
        let reply = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"entities_copy_to","request_id":"vp","document_id":{id},"handles":["{:X}"]}}"#,
            viewport.value()
        ));
        assert_eq!(reply["ok"], true, "{reply}");
        let copied = added_viewports(&document(&app), &before);
        assert_eq!(copied.len(), 1);
        assert_eq!(
            look(&document(&app), copied[0]),
            LOOK,
            "copy to another tab"
        );

        app.active_tab = target;
        let before = added_viewports(&document(&app), &[]);
        let _ = app.insert_layouts_from(&from, vec!["Numbered".into()]);
        let sheet = app.tabs[target]
            .scene
            .current_layout_sheet_viewport_handle();
        let inserted = added_viewports(&document(&app), &before);
        let inserted: Vec<_> = inserted.into_iter().filter(|one| *one != sheet).collect();
        assert_eq!(inserted.len(), 2, "the viewport and its pasted copy");
        for handle in inserted {
            assert_eq!(look(&document(&app), handle), LOOK, "layout of a file");
        }
    }

    /// A layer that comes along with the copied objects keeps its freeze and
    /// its overrides in the copied viewport.
    #[test]
    fn wblock_keeps_the_look_of_a_viewport() {
        let mut app = new_app();
        let (_, viewport) = sheet_and_viewport(&mut app, 1, 2);
        for n in 0..40 {
            add_layer(&mut app, &format!("SPARE {n}"));
        }
        give_look(&mut app, viewport);
        let scene = &mut app.tabs[app.active_tab].scene;
        let mut line = document::entities::Line::from_points(
            document::types::Vector3::ZERO,
            document::types::Vector3::new(1.0, 0.0, 0.0),
        );
        line.common.layer = "HIDDEN".into();
        let line = scene.add_entity(document::EntityType::Line(line));
        let source = &scene.session.document;

        let mut out = document::Document::new();
        let before = added_viewports(&out, &[]);
        crate::modules::insert::wblock::extract_entities_into(source, &[viewport, line], &mut out)
            .unwrap();
        let written = added_viewports(&out, &before);
        assert_eq!(written.len(), 1);
        assert_eq!(look(&out, written[0]), LOOK);
    }

    /// A viewport of a layout inserted from a file is clipped by its own copy of
    /// the outline, and one without an outline stays unclipped.
    #[test]
    fn an_inserted_layout_keeps_the_clip_outline_of_a_viewport() {
        let mut app = new_app();
        let (_, viewport) = sheet_and_viewport(&mut app, 1, 2);
        let scene = &mut app.tabs[app.active_tab].scene;
        let outline = document::entities::Circle::from_center_radius(
            document::types::Vector3::new(150.0, 100.0, 0.0),
            50.0,
        );
        let outline = scene.add_entity(document::EntityType::Circle(outline));
        let mut plain = document::entities::Viewport::new();
        plain.id = 3;
        plain.center = document::types::Vector3::new(500.0, 100.0, 0.0);
        scene.add_entity(document::EntityType::Viewport(Box::new(plain)));
        let document = &mut scene.session.document;
        if let Some(document::EntityType::Viewport(viewport)) = document.get_entity_mut(viewport) {
            viewport.clip_boundary_handle = outline;
            viewport.status.non_rectangular_clipping = true;
        }
        let from = document.clone();

        app.tabs
            .push(crate::app::tab_document::DocumentTab::new_drawing(99));
        app.active_tab = app.tabs.len() - 1;
        // The copies get other handles than their sources.
        for _ in 0..50 {
            app.tabs[app.active_tab]
                .scene
                .session
                .document
                .allocate_handle();
        }
        let _ = app.insert_layouts_from(&from, vec!["Numbered".into()]);

        let document = &app.tabs[app.active_tab].scene.session.document;
        let copies: Vec<_> = document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Circle(_)))
            .map(|entity| entity.common().handle)
            .collect();
        assert_eq!(copies.len(), 1);
        assert_ne!(copies[0], outline);
        let clip_at = |x: f64| {
            let mut viewports = document.entities().filter_map(|entity| match entity {
                document::EntityType::Viewport(viewport) => Some(viewport),
                _ => None,
            });
            let viewport = viewports.find(|viewport| viewport.center.x == x).unwrap();
            (
                viewport.clip_boundary_handle,
                viewport.status.non_rectangular_clipping,
            )
        };
        assert_eq!(clip_at(150.0), (copies[0], true));
        assert_eq!(clip_at(500.0), (document::Handle::NULL, false));
    }

    /// A copied layout shows its layers as the source does, on the sheet and
    /// in its viewports.
    #[test]
    fn a_copied_layout_keeps_the_layer_overrides() {
        let mut app = new_app();
        let (sheet, viewport) = sheet_and_viewport(&mut app, 1, 2);
        let on_sheet = override_layer_zero(&mut app, sheet, 3);
        let in_viewport = override_layer_zero(&mut app, viewport, 8);

        let _ = app.copy_layout_named("Numbered".into(), Some("Copy".into()));

        let scene = &app.tabs[app.active_tab].scene;
        assert_eq!(scene.session.current_layout, "Copy");
        let new_sheet = scene.current_layout_sheet_viewport_handle();
        assert_ne!(new_sheet, sheet);
        assert_eq!(overrides(&app, new_sheet), on_sheet);
        let copies: Vec<_> = layout_viewport_handles(&app)
            .into_iter()
            .filter(|handle| *handle != new_sheet)
            .collect();
        assert_eq!(copies.len(), 1);
        assert_eq!(overrides(&app, copies[0]), in_viewport);
    }

    /// A copied viewport and the viewport of a copied layout follow the
    /// source's view template, with the source's exceptions.
    #[test]
    fn copies_of_a_viewport_keep_its_view_template_and_exceptions() {
        use ocs_session::view_templates as vt;
        let mut app = new_app();
        let (_, viewport) = sheet_and_viewport(&mut app, 1, 2);
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        let layer = document.layers.get("0").unwrap().handle;
        let id = vt::new_id();
        let settings = vt::Settings {
            lineweight: Some(35),
            ..Default::default()
        };
        let rule = vt::Rule {
            pattern: "*".into(),
            settings,
        };
        let template = vt::ViewTemplate {
            id,
            name: "Plan".into(),
            rules: vec![rule],
            ..Default::default()
        };
        vt::store(document, &[template]);
        vt::link(document, viewport, id).unwrap();
        override_layer_zero(&mut app, viewport, 8);
        let own = [
            vt::Property::Color,
            vt::Property::Linetype,
            vt::Property::Lineweight,
            vt::Property::Transparency,
        ]
        .map(|property| (layer, property));
        let before = layout_viewport_handles(&app);
        app.tabs[i].scene.select_entity(viewport, true);

        let _ = app.run_command_line("COPY 0,0 300,0 ");
        let copies = new_viewports(&app, &before);
        assert_eq!(copies.len(), 1, "{}", out(&app));
        let document = &app.tabs[i].scene.session.document;
        assert_eq!(
            vt::link_of(document, copies[0]),
            vt::link_of(document, viewport)
        );
        assert_eq!(vt::exceptions(document, copies[0]), own);

        let _ = app.copy_layout_named("Numbered".into(), Some("Copy".into()));
        let document = &app.tabs[i].scene.session.document;
        let linked = vt::linked_viewports(document, id);
        assert_eq!(linked.len(), 4, "two on each layout");
        for viewport in linked {
            assert_eq!(vt::exceptions(document, viewport), own);
        }
    }

    /// SYNCPVIEWPORTS leaves the layout's own sheet viewport alone: picked
    /// after a viewport onto the model it is neither the master nor synced, so
    /// one viewport is left, nothing changes and the command line says why.
    #[test]
    fn syncpviewports_leaves_the_sheet_viewport_alone() {
        let mut app = new_app();
        let (sheet, viewport) = sheet_and_viewport(&mut app, 1, 2);
        let i = app.active_tab;
        app.tabs[i].scene.select_entity(viewport, true);
        app.tabs[i].scene.select_entity(sheet, false);
        app.finish_pending_history(i);
        app.tabs[i].dirty = false;
        let sheet_view_height = vp(&app, sheet).view_height;
        let undo_before = app.tabs[i].history.undo_stack.len();

        let _ = app.run_command_line("SYNCPVIEWPORTS");
        app.finish_pending_history(i);

        assert_eq!(
            vp(&app, sheet).view_height,
            sheet_view_height,
            "the sheet viewport keeps its view"
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before, "no undo step is kept");
        assert!(!app.tabs[i].dirty, "the drawing stays unchanged");
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .unwrap_or_default()
                .contains("select two or more viewports"),
            "{:?}",
            app.command_line.last_error
        );
    }


    /// ALIGNSPACE with the layout's own sheet viewport picked, numbered 2,
    /// aligns the viewport onto the model numbered 1 instead.
    #[test]
    fn alignspace_takes_a_viewport_numbered_1_not_the_sheet_numbered_2() {
        let mut app = new_app();
        let (sheet, viewport) = sheet_and_viewport(&mut app, 2, 1);
        let i = app.active_tab;
        app.tabs[i].scene.select_entity(sheet, true);

        let _ = app.update(crate::app::Message::Command("ALIGNSPACE".into()));

        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        assert_eq!(
            app.pending.alignspace_pending.as_ref().map(|(aligned, _)| *aligned),
            Some(viewport),
            "ALIGNSPACE aligns the viewport onto the model, not the sheet"
        );
    }


    /// MVSETUP's scale step reaches a viewport onto the model numbered 1 and
    /// leaves the layout's own sheet viewport, numbered 2, as it is.
    #[test]
    fn mvsetup_scales_a_viewport_numbered_1_and_not_the_sheet_numbered_2() {
        let mut app = new_app();
        let (sheet, viewport) = sheet_and_viewport(&mut app, 2, 1);
        let sheet_view_height = vp(&app, sheet).view_height;

        app.handle_scale_viewports(vec![sheet, viewport], 0.02);

        let eff = effective_scale(&app, viewport);
        assert!(
            (eff - 0.02).abs() < 1e-9,
            "MVSETUP scales the picked viewport numbered 1 (got {eff})"
        );
        assert_eq!(
            vp(&app, sheet).view_height,
            sheet_view_height,
            "the sheet viewport keeps its view"
        );
    }


    /// A layout whose own sheet viewport is numbered `sheet_id`, beside one
    /// viewport onto the model numbered `viewport_id`, at 1:10, with a line in
    /// the model for it to show. The sheet is the viewport the layout lists
    /// first, whatever its number.
    fn sheet_and_viewport(
        app: &mut OpenCADStudio,
        sheet_id: i16,
        viewport_id: i16,
    ) -> (document::Handle, document::Handle) {
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        scene.add_entity(document::EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::ZERO,
            document::types::Vector3::new(100.0, 0.0, 0.0),
        )));
        scene.session.document.add_layout("Numbered").unwrap();
        scene.set_current_layout("Numbered".into());
        let sheet = scene.current_layout_sheet_viewport_handle();
        assert!(sheet.is_valid(), "a new layout has its own sheet viewport");
        let mut viewport = document::entities::Viewport::new();
        viewport.id = viewport_id;
        viewport.center = document::types::Vector3::new(150.0, 100.0, 0.0);
        viewport.width = 200.0;
        viewport.height = 150.0;
        viewport.view_height = 1500.0;
        viewport.custom_scale = 0.1;
        viewport.view_direction = document::types::Vector3::UNIT_Z;
        viewport.turn_on();
        let viewport = scene.add_entity(document::EntityType::Viewport(Box::new(viewport)));
        if let Some(document::EntityType::Viewport(sheet_viewport)) =
            scene.session.document.get_entity_mut(sheet)
        {
            sheet_viewport.id = sheet_id;
        }
        scene.bump_geometry();
        assert_eq!(scene.current_layout_sheet_viewport_handle(), sheet);
        (sheet, viewport)
    }

    /// VPSCALE and VPLOCK reach a viewport onto the model numbered 1 and leave
    /// the layout's own sheet viewport, numbered 2, as it is: the sheet is told
    /// by the layout's stored order, not by its number.
    #[test]
    fn vpscale_and_vplock_reach_a_viewport_numbered_1_beside_a_sheet_numbered_2() {
        let mut app = new_app();
        let (sheet, viewport) = sheet_and_viewport(&mut app, 2, 1);
        let i = app.active_tab;
        let unit = app.tabs[i].scene.default_scale_unit_factor();
        let sheet_view_height = vp(&app, sheet).view_height;

        let _ = app.run_command_line("VPSCALE 1:50");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        let eff = effective_scale(&app, viewport);
        assert!(
            (eff - 0.02 * unit).abs() < 1e-9,
            "with nothing picked VPSCALE scales the viewport onto the model (got {eff})"
        );

        app.tabs[i].scene.select_entity(viewport, true);
        let _ = app.run_command_line("VPSCALE 1:100");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        let eff = effective_scale(&app, viewport);
        assert!(
            (eff - 0.01 * unit).abs() < 1e-9,
            "VPSCALE scales the picked viewport numbered 1 (got {eff})"
        );

        app.tabs[i].scene.session.deselect_all();
        let _ = app.run_command_line("VPLOCK ON");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        assert!(vp(&app, viewport).status.locked, "VPLOCK locks the viewport onto the model");
        assert!(!vp(&app, sheet).status.locked, "the sheet viewport stays unlocked");
        assert_eq!(
            vp(&app, sheet).view_height,
            sheet_view_height,
            "the sheet viewport keeps its view"
        );
    }

    fn new_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app
    }

    fn lines(app: &mut OpenCADStudio) -> Vec<(f64, f64, f64, f64)> {
        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
        q["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["start"][0].as_f64().unwrap(),
                    e["start"][1].as_f64().unwrap(),
                    e["end"][0].as_f64().unwrap(),
                    e["end"][1].as_f64().unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn scale_copy_keeps_the_source_and_adds_a_scaled_duplicate() {
        let mut app = new_app();
        let _ = app.run_command_line("LINE 0,0 10,0");
        let _ = app.run_command_line("SELECTALL");
        let _ = app.run_command_line("SCALE 0,0 C 2");
        let mut got = lines(&mut app);
        got.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap());
        assert_eq!(got.len(), 2, "{got:?}");
        assert!((got[0].2 - 10.0).abs() < 1e-9, "{got:?}");
        assert!((got[1].2 - 20.0).abs() < 1e-9, "{got:?}");
    }

    #[test]
    fn rotate_copy_keeps_the_source_and_adds_a_rotated_duplicate() {
        let mut app = new_app();
        let _ = app.run_command_line("LINE 0,0 10,0");
        let _ = app.run_command_line("SELECTALL");
        let _ = app.run_command_line("ROTATE 0,0 C 90");
        let mut got = lines(&mut app);
        got.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap());
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(
            (got[0].2 - 0.0).abs() < 1e-6 && (got[0].3 - 10.0).abs() < 1e-6,
            "{got:?}"
        );
        assert!((got[1].2 - 10.0).abs() < 1e-6, "{got:?}");
    }

    fn out(app: &OpenCADStudio) -> String {
        app.command_line.history_plain_text().trim().to_string()
    }

    fn enter_layout(app: &mut OpenCADStudio) {
        let i = app.active_tab;
        let name = app.tabs[i]
            .scene
            .layout_names()
            .into_iter()
            .find(|name| name != "Model")
            .expect("a paper layout");
        app.tabs[i].scene.set_current_layout(name);
        app.tabs[i].scene.load_current_layout_state();
    }

    fn layout_viewport_handles(app: &OpenCADStudio) -> Vec<document::Handle> {
        let i = app.active_tab;
        let layout_block = app.tabs[i].scene.current_layout_block_handle_pub();
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Viewport(vp)
                    if vp.id > 1 && vp.common.owner_handle == layout_block =>
                {
                    Some(vp.common.handle)
                }
                _ => None,
            })
            .collect()
    }

    fn vp(app: &OpenCADStudio, handle: document::Handle) -> &document::entities::Viewport {
        match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
            Some(document::EntityType::Viewport(vp)) => vp,
            _ => panic!("viewport missing"),
        }
    }

    fn effective_scale(app: &OpenCADStudio, handle: document::Handle) -> f64 {
        let vp = vp(app, handle);
        crate::scene::vp_effective_scale(vp.custom_scale, vp.view_height, vp.height)
    }

    #[test]
    fn vpscale_sets_the_viewport_plot_scale_and_reports_it() {
        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);
        let _ = app.run_command_line("VPORTS SINGLE");
        let _ = app.feed_active_cmd("F");
        let handles = layout_viewport_handles(&app);
        assert_eq!(handles.len(), 1, "{}", out(&app));

        assert!(app.command_line.last_error.is_none());
        let _ = app.run_command_line("VPSCALE 1:50");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        let eff = effective_scale(&app, handles[0]);
        // VPSCALE is a physical sheet scale: metre drawings require
        // 1000 / 50 paper units per model unit, not the raw 1/50.
        let expected = 0.02 * app.tabs[app.active_tab].scene.default_scale_unit_factor();
        assert!(
            (eff - expected).abs() < 1e-9,
            "the viewport is not at 1:50 (got {eff}, expected {expected})"
        );

        let text = out(&app);
        assert!(text.contains("VPSCALE"), "{text}");

        assert!(app.command_line.last_error.is_none());
        let _ = app.run_command_line("VPSCALE ?");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        let text = out(&app);
        assert!(text.contains("1:50"), "{text}");
    }

    /// A ratio is a sheet scale whether or not the scale list names it: in a
    /// metre drawing 1:40 and 1:750 sit beside 1:50, not a thousand times
    /// away. A bare number stays the paper / model factor `ZOOM nXP` takes.
    #[test]
    fn vpscale_takes_a_ratio_the_list_does_not_name_as_a_sheet_scale_too() {
        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);
        let _ = app.run_command_line("VPORTS SINGLE");
        let _ = app.feed_active_cmd("F");
        let handles = layout_viewport_handles(&app);
        assert_eq!(handles.len(), 1, "{}", out(&app));
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = 6; // metres
        let unit = app.tabs[i].scene.default_scale_unit_factor();
        assert_eq!(unit, 1000.0, "millimetres of paper to a metre");

        for (text, ratio) in [
            ("1:50", 1.0 / 50.0),
            ("1:40", 1.0 / 40.0),
            ("1:750", 1.0 / 750.0),
            ("2:3", 2.0 / 3.0),
        ] {
            let _ = app.run_command_line(&format!("VPSCALE {text}"));
            assert!(app.command_line.last_error.is_none(), "{}", out(&app));
            let eff = effective_scale(&app, handles[0]);
            let expected = ratio * unit;
            assert!(
                (eff - expected).abs() < 1e-9 * expected,
                "VPSCALE {text}: the viewport is at {eff}, a sheet scale of {text} is {expected}"
            );
        }

        let _ = app.run_command_line("VPSCALE 0.02");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        let eff = effective_scale(&app, handles[0]);
        assert!(
            (eff - 0.02).abs() < 1e-12,
            "a bare factor is paper units to a model unit, got {eff}"
        );
    }

    /// A scale typed in the status bar's menu joins the drawing's list as a
    /// sheet scale, and goes with the viewport's change in one undo (#6240).
    #[test]
    fn a_scale_typed_in_the_menu_scales_the_viewport_and_joins_the_list() {
        use crate::ui::message::Message;
        use crate::ui::messages::StatusBarMsg;
        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);
        let _ = app.run_command_line("VPORTS SINGLE");
        let _ = app.feed_active_cmd("F");
        let vp = layout_viewport_handles(&app)[0];
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = 6; // metres
        let unit = app.tabs[i].scene.default_scale_unit_factor();
        let _ = app.run_command_line("VPSCALE 1:50");
        let type_scale = |app: &mut OpenCADStudio, text: &str| {
            let _ = app.update(Message::StatusBar(StatusBarMsg::ViewportScaleInput(text.into())));
            let _ = app.update(Message::StatusBar(StatusBarMsg::SubmitViewportScale));
        };
        let listed = |app: &OpenCADStudio, name: &str| {
            let list = app.tabs[i].scene.scale_picker_list();
            list.iter().filter(|(n, _, _)| n == name).count()
        };
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9 * b;

        type_scale(&mut app, "1:33");
        assert!(near(effective_scale(&app, vp), unit / 33.0), "{}", effective_scale(&app, vp));
        assert_eq!(listed(&app, "1:33"), 1);
        assert_eq!(app.tabs[i].scene.displayed_annotation_scale_name(), "1:33");

        // The same ratio in other words is the scale that is there.
        type_scale(&mut app, "1 : 33.0");
        assert_eq!(listed(&app, "1 : 33.0"), 0);

        type_scale(&mut app, "nonsense");
        assert!(app.command_line.last_error.is_some());
        assert!(near(effective_scale(&app, vp), unit / 33.0));

        let _ = app.run_command_line("VPSCALE 1:75");
        assert!(near(effective_scale(&app, vp), unit / 75.0));
        assert!(out(&app).contains("custom 1:75"), "{}", out(&app));
        let _ = app.run_command_line("U");
        assert!(near(effective_scale(&app, vp), unit / 33.0), "VPSCALE is undone");
        let _ = app.run_command_line("U");
        if listed(&app, "1:33") == 1 {
            // The step of the same ratio typed again.
            let _ = app.run_command_line("U");
        }
        assert!(near(effective_scale(&app, vp), unit / 50.0));
        assert_eq!(listed(&app, "1:33"), 0);
    }

    /// A drawing in a unit that the units picker does not offer has a size
    /// too: its sheet scales use it. US survey feet go with inches of paper,
    /// decimeters with millimetres.
    #[test]
    fn vpscale_is_a_sheet_scale_in_a_unit_the_picker_does_not_offer() {
        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);
        let _ = app.run_command_line("VPORTS SINGLE");
        let _ = app.feed_active_cmd("F");
        let handles = layout_viewport_handles(&app);
        assert_eq!(handles.len(), 1, "{}", out(&app));
        let i = app.active_tab;

        let survey_foot_in_inches = 1_200_000.0 / 3_937.0 / 25.4;
        for (code, unit_name, expected_unit) in [
            (21, "US survey feet", survey_foot_in_inches),
            (14, "decimeters", 100.0),
        ] {
            app.tabs[i].scene.session.document.header.insertion_units = code;
            let unit = app.tabs[i].scene.default_scale_unit_factor();
            assert!(
                (unit - expected_unit).abs() < 1e-9 * expected_unit,
                "{unit_name}: one drawing unit is {unit} paper units, expected {expected_unit}"
            );

            let _ = app.run_command_line("VPSCALE 1:50");
            assert!(app.command_line.last_error.is_none(), "{}", out(&app));
            let eff = effective_scale(&app, handles[0]);
            let expected = expected_unit / 50.0;
            assert!(
                (eff - expected).abs() < 1e-9 * expected,
                "{unit_name}: VPSCALE 1:50 gives {eff}, a sheet scale of 1:50 is {expected}"
            );
        }
    }

    /// DWGUNITS converts from a unit that the picker does not offer: a line
    /// of 10 US survey feet is 3.048006 m long, and the drawing says metres.
    #[test]
    fn dwgunits_converts_a_drawing_in_us_survey_feet() {
        let mut app = new_app();
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = 21;
        let _ = app.run_command_line("LINE 0,0 10,0 ");
        assert_eq!(
            lines(&mut app),
            vec![(0.0, 0.0, 10.0, 0.0)],
            "{}",
            out(&app)
        );

        let _ = app.run_command_line("DWGUNITS m Yes");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));

        assert_eq!(app.tabs[i].scene.session.document.header.insertion_units, 6);
        let converted = lines(&mut app);
        let expected = 10.0 * 1_200.0 / 3_937.0;
        assert!(
            (converted[0].2 - expected).abs() < 1e-9,
            "the line ends at x = {}, expected {expected}\n{}",
            converted[0].2,
            out(&app)
        );
        let text = out(&app);
        assert!(text.contains("US Survey Feet"), "{text}");
    }

    /// A sheet laid out in the drawing's own unit converts with it (#3851):
    /// an inch drawing drawn on an inch page becomes a millimetre drawing on
    /// a millimetre page, its paper-space objects and viewports 25.4× larger
    /// and the viewport scales unchanged.
    #[test]
    fn dwgunits_converts_paper_space_laid_out_in_the_drawing_unit() {
        let mut app = new_app();
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = 1;
        enter_layout(&mut app);
        let name = app.tabs[i].scene.session.current_layout.clone();
        for object in app.tabs[i].scene.session.document.objects.values_mut() {
            if let document::objects::ObjectType::Layout(l) = object {
                if l.name == name {
                    l.plot_paper_units = 0;
                    l.plot_scale_numerator = 1.0;
                    l.plot_scale_denominator = 1.0;
                    l.plot_flags.use_standard_scale = false;
                }
            }
        }
        let _ = app.run_command_line("VPORTS SINGLE");
        let _ = app.feed_active_cmd("F");
        let vps = layout_viewport_handles(&app);
        assert_eq!(vps.len(), 1, "{}", out(&app));
        let (w0, s0) = (vp(&app, vps[0]).width, vp(&app, vps[0]).scale());
        let _ = app.run_command_line("LINE 0,0 10,0 ");

        let _ = app.run_command_line("DWGUNITS mm Yes");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));

        assert_eq!(lines(&mut app), vec![(0.0, 0.0, 254.0, 0.0)], "{}", out(&app));
        let v = vp(&app, vps[0]);
        assert!((v.width - w0 * 25.4).abs() < 1e-6, "{}", out(&app));
        assert!((v.scale() - s0).abs() < 1e-9, "{}", out(&app));
        let page = app.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|object| match object {
                document::objects::ObjectType::Layout(l) if l.name == name => {
                    Some(l.plot_paper_units)
                }
                _ => None,
            });
        assert_eq!(page, Some(1));
    }

    #[test]
    fn vp_lock_toggles_the_viewport_display_lock() {
        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        enter_layout(&mut app);
        let _ = app.run_command_line("VPORTS SINGLE");
        let _ = app.feed_active_cmd("F");
        let handles = layout_viewport_handles(&app);
        assert_eq!(handles.len(), 1, "{}", out(&app));

        let _ = app.run_command_line("VPLOCK ON");
        assert!(!app.command_line.last_error.is_some(), "{}", out(&app));
        assert!(vp(&app, handles[0]).status.locked);

        let _ = app.run_command_line("VPLOCK TOGGLE");
        assert!(!app.command_line.last_error.is_some(), "{}", out(&app));
        assert!(!vp(&app, handles[0]).status.locked);

        let _ = app.run_command_line("VPLOCK OFF");
        assert!(!app.command_line.last_error.is_some(), "{}", out(&app));
        assert!(!vp(&app, handles[0]).status.locked);
    }

    #[test]
    fn vpscale_in_model_space_is_refused() {
        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);

        let _ = app.run_command_line("VPSCALE 1:50");
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .unwrap_or_default()
                .contains("switch to a paper layout first"),
            "{:?}",
            app.command_line.last_error
        );
    }

    #[test]
    fn objectscale_adds_an_explicit_scale_and_delete_removes_it() {
        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("TEXT 0,0 2 0 hello");
        let _ = app.run_command_line("SELECTALL");
        let i = app.active_tab;
        let handle = app.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .next()
            .expect("the text is selected");

        let _ = app.run_command_line("OBJECTSCALE ADD 1:100");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        let after_add =
            crate::scene::annotative::object_scale_memberships(&app.tabs[i].scene.session.document, handle);
        assert!(
            after_add.iter().any(|(name, _)| name == "1:100"),
            "{after_add:?}"
        );

        let _ = app.run_command_line("OBJECTSCALE DELETE 1:100");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        let after_del =
            crate::scene::annotative::object_scale_memberships(&app.tabs[i].scene.session.document, handle);
        assert!(
            !after_del.iter().any(|(name, _)| name == "1:100"),
            "{after_del:?}"
        );
    }

    #[test]
    fn tablestyle_set_applies_an_existing_style() {
        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("TABLESTYLE NEW MYPAPER");
        let _ = app.run_command_line("TABLESTYLE SET MYPAPER");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        let current = app.tabs[app.active_tab]
            .scene
            .session.document
            .header
            .current_table_style_name
            .clone();
        assert_eq!(current, "MYPAPER");
    }

    fn model_lines(app: &OpenCADStudio) -> Vec<document::Handle> {
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Line(line) => Some(line.common.handle),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn group_rename_add_and_remove_edit_an_existing_group() {
        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("LINE 0,0 10,0");
        let _ = app.run_command_line("LINE 0,5 10,5");
        let _ = app.run_command_line("LINE 0,9 10,9");
        let i = app.active_tab;
        let lines = model_lines(&app);
        assert_eq!(lines.len(), 3, "{lines:?}");
        app.tabs[i]
            .scene
            .create_group("MYGROUP".to_string(), vec![lines[0], lines[1]]);

        let _ = app.run_command_line("GROUP RENAME MYGROUP TEAM");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        let names: Vec<String> = app.tabs[i].scene.session.groups().map(|g| g.name.clone()).collect();
        assert_eq!(names, vec!["TEAM".to_string()], "{names:?}");
        let renamed = app.tabs[i]
            .scene
            .session.groups()
            .find(|g| g.name == "TEAM")
            .cloned()
            .expect("the renamed group");
        assert_eq!(renamed.entities.len(), 2, "{:?}", renamed.entities);
        let keyed = app.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|object| match object {
                document::objects::ObjectType::Dictionary(dict) => dict
                    .entries
                    .iter()
                    .find(|(key, _)| key == "TEAM")
                    .map(|_| ()),
                _ => None,
            });
        assert!(keyed.is_some(), "the group dictionary lost the new name");

        let add = format!("GROUP ADD TEAM {:X}", lines[2].value());
        let _ = app.run_command_line(&add);
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        let group = app.tabs[i]
            .scene
            .session.groups()
            .find(|g| g.name == "TEAM")
            .cloned()
            .expect("the group");
        assert!(group.contains(lines[2]), "{:?}", group.entities);

        let remove = format!("GROUP REMOVE TEAM {:X}", lines[0].value());
        let _ = app.run_command_line(&remove);
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        let group = app.tabs[i]
            .scene
            .session.groups()
            .find(|g| g.name == "TEAM")
            .cloned()
            .expect("the group");
        assert!(!group.contains(lines[0]), "{:?}", group.entities);
        assert!(group.contains(lines[1]), "{:?}", group.entities);

        let _ = app.run_command_line("GROUP RENAME NOSUCH OTHER");
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .unwrap_or_default()
                .contains("no group named"),
            "{:?}",
            app.command_line.last_error
        );
    }

    /// #2805: GROUPEDIT picks a group by a member, takes members out one
    /// pick at a time, adds a selection and renames, each one undo step.
    #[test]
    fn groupedit_removes_adds_and_renames() {
        use crate::app::Message;
        use crate::command::StepInput;
        use glam::DVec3;
        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let _ = app.run_command_line("LINE 0,0 10,0");
        let _ = app.run_command_line("LINE 0,5 10,5");
        let _ = app.run_command_line("LINE 0,9 10,9");
        let lines = model_lines(&app);
        app.tabs[i]
            .scene
            .create_group("G".to_string(), vec![lines[0], lines[1]]);
        let members = |app: &OpenCADStudio| {
            app.tabs[i]
                .scene
                .session.groups()
                .map(|g| (g.name.clone(), g.entities.clone()))
                .collect::<Vec<_>>()
        };

        let _ = app.dispatch_command("GROUPEDIT");
        let _ = app.feed_command(StepInput::EntityPick(lines[1], DVec3::ZERO));
        let _ = app.feed_command(StepInput::Text("R".into()));
        let _ = app.feed_command(StepInput::EntityPick(lines[0], DVec3::ZERO));
        let _ = app.feed_command(StepInput::Enter);
        assert_eq!(members(&app), vec![("G".to_string(), vec![lines[1]])]);

        let _ = app.dispatch_command("GROUPEDIT");
        let _ = app.feed_command(StepInput::Text("N".into()));
        let _ = app.feed_command(StepInput::Text("G".into()));
        let _ = app.feed_command(StepInput::Text("A".into()));
        let _ = app.feed_command(StepInput::SelectionComplete(vec![lines[2]]));
        // Picks build up until Enter ends the step.
        assert_eq!(members(&app), vec![("G".to_string(), vec![lines[1]])]);
        let _ = app.feed_command(StepInput::Enter);
        let _ = app.dispatch_command("GROUPEDIT");
        let _ = app.feed_command(StepInput::Text("N".into()));
        let _ = app.feed_command(StepInput::Text("G".into()));
        let _ = app.feed_command(StepInput::Text("REN".into()));
        let _ = app.feed_command(StepInput::Text("H".into()));
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        assert_eq!(members(&app), vec![("H".to_string(), vec![lines[1], lines[2]])]);

        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
        assert_eq!(members(&app), vec![("G".to_string(), vec![lines[1], lines[2]])]);
    }

    /// UNGROUP on a group picked whole drops its box and centre grip at
    /// once, not at the next click.
    #[test]
    fn ungroup_clears_the_group_box_and_grip() {
        let mut app = new_app();
        app.prefs.group_display_mode = 2;
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let _ = app.run_command_line("LINE 0,0 10,0");
        let _ = app.run_command_line("LINE 0,5 10,5");
        let lines = model_lines(&app);
        let group_grips = |app: &OpenCADStudio| {
            app.tabs[i]
                .selected_grips
                .iter()
                .filter(|grip| grip.id == crate::scene::GROUP_GRIP_ID)
                .count()
        };
        app.tabs[i]
            .scene
            .create_group("G".to_string(), vec![lines[0], lines[1]]);
        app.tabs[i].scene.select_entities(&lines);
        app.refresh_selected_grips();
        assert_eq!(app.tabs[i].group_boxes.len(), 1, "{}", out(&app));
        assert!(group_grips(&app) > 0, "{}", out(&app));

        let _ = app.run_command_line("UNGROUP");
        assert_eq!(app.tabs[i].scene.session.groups().count(), 0, "{}", out(&app));
        assert!(app.tabs[i].group_boxes.is_empty(), "{}", out(&app));
        assert_eq!(group_grips(&app), 0, "{}", out(&app));
        // The members stay picked, now with their own grips.
        assert_eq!(
            app.tabs[i].scene.selected_entities().len(),
            2,
            "{}",
            out(&app)
        );
        assert!(!app.tabs[i].selected_grips.is_empty(), "{}", out(&app));
    }

    #[test]
    fn qselect_command_line_compares_negates_and_matches_wildcards() {
        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("LINE 0,0 10,0");
        let _ = app.run_command_line("LINE 0,5 40,5");
        let _ = app.run_command_line("CIRCLE 100,100 5");
        let count = |app: &OpenCADStudio| app.tabs[app.active_tab].scene.selected_entities().len();

        // Numeric comparison: only the 40-long line.
        let _ = app.run_command_line("QSELECT LENGTH > 20");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));
        assert_eq!(count(&app), 1, "{}", out(&app));

        // Type equality ignores case.
        let _ = app.run_command_line("QSELECT TYPE line");
        assert_eq!(count(&app), 2, "{}", out(&app));

        // Wildcards work on the type name too.
        let _ = app.run_command_line("QSELECT TYPE L*");
        assert_eq!(count(&app), 2, "{}", out(&app));

        // NOT turns the test around: everything that is not a line.
        let _ = app.run_command_line("QSELECT NOT TYPE LINE");
        assert_eq!(count(&app), 1, "{}", out(&app));
        let selected = app.tabs[app.active_tab].scene.selected_entities();
        assert!(
            matches!(selected[0].1, document::EntityType::Circle(_)),
            "the circle should be the only match"
        );

        // A malformed line keeps the selection and states the form.
        let _ = app.run_command_line("QSELECT LENGTH >");
        assert_eq!(count(&app), 1, "{}", out(&app));
        assert!(out(&app).contains("a value is needed"), "{}", out(&app));
    }

    #[test]
    fn burst_explodes_a_block_and_keeps_attribute_values_as_text() {
        use document::entities::{AttributeDefinition, AttributeEntity, Insert};
        use document::types::Vector3;

        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;

        let mut record = document::tables::BlockRecord::new("TAGBLOCK");
        record.handle = doc.allocate_handle();
        let owner = record.handle;
        doc.block_records.add(record).unwrap();

        let mut line = document::entities::Line::new();
        line.start = Vector3::new(0.0, 0.0, 0.0);
        line.end = Vector3::new(10.0, 0.0, 0.0);
        line.common.owner_handle = owner;
        let line_handle = doc.add_entity(document::EntityType::Line(line)).unwrap();

        let mut variable =
            AttributeDefinition::new("STATUS".into(), "Status".into(), "DEFAULT".into());
        variable.insertion_point = Vector3::new(1.0, 1.0, 0.0);
        variable.alignment_point = variable.insertion_point;
        variable.height = 2.5;
        variable.common.owner_handle = owner;
        let variable_handle = doc
            .add_entity(document::EntityType::AttributeDefinition(Box::new(variable.clone())))
            .unwrap();

        let mut constant = AttributeDefinition::new("SHEET".into(), String::new(), "A-101".into());
        constant.insertion_point = Vector3::new(1.0, 4.0, 0.0);
        constant.alignment_point = constant.insertion_point;
        constant.flags.constant = true;
        constant.common.owner_handle = owner;
        let constant_handle = doc
            .add_entity(document::EntityType::AttributeDefinition(Box::new(constant)))
            .unwrap();

        let record = doc.block_records.get_mut("TAGBLOCK").unwrap();
        record.entity_handles = vec![line_handle, variable_handle, constant_handle];

        let mut insert = Insert::new("TAGBLOCK", Vector3::new(100.0, 50.0, 0.0));
        let mut attribute = AttributeEntity::from_definition(&variable, Some("ACTIVE".into()));
        attribute.insertion_point = Vector3::new(101.0, 51.0, 0.0);
        attribute.alignment_point = attribute.insertion_point;
        insert.attributes.push(attribute);
        let insert_handle = doc
            .add_entity(document::EntityType::Insert(Box::new(insert)))
            .unwrap();

        let _ = app.run_command_line("SELECTALL");
        let _ = app.run_command_line("BURST");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));

        let doc = &app.tabs[i].scene.session.document;
        assert!(
            doc.get_entity(insert_handle).is_none(),
            "the reference itself must be gone"
        );
        let texts: Vec<(String, f64, f64)> = doc
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Text(text) => Some((
                    text.value.clone(),
                    text.insertion_point.x,
                    text.insertion_point.y,
                )),
                _ => None,
            })
            .collect();
        assert!(
            texts.contains(&("ACTIVE".to_string(), 101.0, 51.0)),
            "the reference's value must survive as text: {texts:?}"
        );
        assert!(
            texts.contains(&("A-101".to_string(), 101.0, 54.0)),
            "a constant attribute's value must survive at its placed point: {texts:?}"
        );
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert!(
            !doc.entities()
                .any(|entity| matches!(entity, document::EntityType::AttributeEntity(_))),
            "no attribute instance may remain"
        );
    }

    #[test]
    fn attredef_takes_the_reference_attributes_as_the_new_definitions() {
        use document::entities::{AttributeDefinition, AttributeEntity, Insert};
        use document::types::Vector3;

        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;

        let mut record = document::tables::BlockRecord::new("TAGBLOCK");
        record.handle = doc.allocate_handle();
        let owner = record.handle;
        doc.block_records.add(record).unwrap();

        let mut line = document::entities::Line::new();
        line.start = Vector3::new(0.0, 0.0, 0.0);
        line.end = Vector3::new(10.0, 0.0, 0.0);
        line.common.owner_handle = owner;
        let line_handle = doc.add_entity(document::EntityType::Line(line)).unwrap();

        let mut definition =
            AttributeDefinition::new("STATUS".into(), "Status".into(), "DEFAULT".into());
        definition.insertion_point = Vector3::new(1.0, 1.0, 0.0);
        definition.alignment_point = definition.insertion_point;
        definition.height = 2.5;
        definition.common.owner_handle = owner;
        let definition_handle = doc
            .add_entity(document::EntityType::AttributeDefinition(
                Box::new(definition.clone()),
            ))
            .unwrap();
        doc.block_records
            .get_mut("TAGBLOCK")
            .unwrap()
            .entity_handles = vec![line_handle, definition_handle];

        let mut insert = Insert::new("TAGBLOCK", Vector3::new(100.0, 50.0, 0.0));
        let mut attribute = AttributeEntity::from_definition(&definition, Some("ACTIVE".into()));
        attribute.insertion_point = Vector3::new(101.0, 51.0, 0.0);
        attribute.alignment_point = attribute.insertion_point;
        insert.attributes.push(attribute);
        let insert_handle = doc
            .add_entity(document::EntityType::Insert(Box::new(insert)))
            .unwrap();

        // The reference is the authority: its value and placement changed.
        if let Some(document::EntityType::Insert(insert)) = doc.get_entity_mut(insert_handle) {
            insert.attributes[0].value = "CHANGED".into();
            insert.attributes[0].insertion_point = Vector3::new(105.0, 52.0, 0.0);
            insert.attributes[0].alignment_point = Vector3::new(105.0, 52.0, 0.0);
        }

        let _ = app.run_command_line("ATTREDEF TAGBLOCK");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));

        let doc = &app.tabs[i].scene.session.document;
        let definitions: Vec<_> = doc
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::AttributeDefinition(definition) => Some(definition),
                _ => None,
            })
            .collect();
        assert_eq!(definitions.len(), 1, "the old definition must be replaced");
        let definition = definitions[0];
        assert_eq!(definition.tag, "STATUS");
        assert_eq!(
            definition.default_value, "CHANGED",
            "the reference value becomes the new default"
        );
        assert!(
            (definition.insertion_point.x - 5.0).abs() < 1e-9
                && (definition.insertion_point.y - 2.0).abs() < 1e-9,
            "the placement is folded back into block space: {:?}",
            definition.insertion_point
        );

        let Some(document::EntityType::Insert(insert)) = doc.get_entity(insert_handle) else {
            panic!("reference gone");
        };
        assert_eq!(insert.attributes.len(), 1);
        assert_eq!(insert.attributes[0].value, "CHANGED");
        assert!(
            (insert.attributes[0].insertion_point.x - 105.0).abs() < 1e-9
                && (insert.attributes[0].insertion_point.y - 52.0).abs() < 1e-9,
            "the synchronised attribute keeps the reference's placement: {:?}",
            insert.attributes[0].insertion_point
        );
    }

    /// A block with one line and the given attribute definitions.
    fn block_with_attributes(
        app: &mut crate::app::OpenCADStudio,
        name: &str,
        definitions: &[(&str, &str, &str)],
    ) -> (document::Handle, Vec<document::Handle>) {
        use document::entities::{AttributeDefinition, Line};
        use document::types::Vector3;

        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let mut record = document::tables::BlockRecord::new(name);
        record.handle = doc.allocate_handle();
        let owner = record.handle;
        doc.block_records.add(record).unwrap();

        let mut line = Line::new();
        line.start = Vector3::new(0.0, 0.0, 0.0);
        line.end = Vector3::new(10.0, 0.0, 0.0);
        line.common.owner_handle = owner;
        let line_handle = doc.add_entity(document::EntityType::Line(line)).unwrap();

        let mut handles = vec![line_handle];
        for (tag, prompt, default) in definitions {
            let mut definition =
                AttributeDefinition::new((*tag).into(), (*prompt).into(), (*default).into());
            definition.insertion_point = Vector3::new(1.0, 1.0, 0.0);
            definition.alignment_point = definition.insertion_point;
            definition.common.owner_handle = owner;
            let handle = doc
                .add_entity(document::EntityType::AttributeDefinition(Box::new(definition)))
                .unwrap();
            handles.push(handle);
        }
        doc.block_records.get_mut(name).unwrap().entity_handles = handles.clone();
        (owner, handles)
    }

    #[test]
    fn xplode_stamps_the_named_properties_on_the_pieces() {
        use document::entities::Insert;
        use document::types::Vector3;

        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        block_with_attributes(&mut app, "XUNIT", &[]);
        let doc = &mut app.tabs[i].scene.session.document;
        doc.layers
            .add(document::tables::Layer::new("DEST"))
            .unwrap();
        let insert = Insert::new("XUNIT", Vector3::new(5.0, 5.0, 0.0));
        let insert_handle = doc
            .add_entity(document::EntityType::Insert(Box::new(insert)))
            .unwrap();
        app.tabs[i].scene.session.selection_set.selected.insert(insert_handle);

        let _ = app.run_command_line("XPLODE COLOR 1 LAYER DEST LINETYPE DASHED LINEWEIGHT 0.50");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));

        let doc = &app.tabs[i].scene.session.document;
        assert!(
            doc.get_entity(insert_handle).is_none(),
            "the reference itself must be gone"
        );
        let pieces: Vec<_> = doc
            .entities()
            .filter(|entity| {
                matches!(entity, document::EntityType::Line(_)) && entity.common().layer == "DEST"
            })
            .collect();
        assert_eq!(pieces.len(), 1, "one line comes out");
        let common = pieces[0].common();
        assert_eq!(common.color, document::types::Color::Index(1));
        assert_eq!(common.layer, "DEST");
        assert_eq!(common.linetype, "DASHED");
        assert_eq!(
            common.line_weight,
            document::types::LineWeight::Value(50),
            "0.50 mm is 50 hundredths"
        );
    }

    #[test]
    fn blockreplace_retargets_references_and_keeps_values_by_tag() {
        use document::entities::{AttributeEntity, Insert};
        use document::types::Vector3;

        let mut app = new_app();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        block_with_attributes(
            &mut app,
            "OLDBLOCK",
            &[("TAG", "Tag?", "OLD"), ("OLDONLY", "Old?", "X")],
        );
        block_with_attributes(
            &mut app,
            "NEWBLOCK",
            &[("TAG", "Tag?", "NEW"), ("NEWONLY", "New?", "D")],
        );

        let doc = &mut app.tabs[i].scene.session.document;
        let definition =
            match doc.get_entity(doc.block_records.get("OLDBLOCK").unwrap().entity_handles[1]) {
                Some(document::EntityType::AttributeDefinition(definition)) => definition.clone(),
                _ => panic!("the old definition is there"),
            };
        let mut insert = Insert::new("OLDBLOCK", Vector3::new(20.0, 10.0, 0.0));
        insert.attributes.push(AttributeEntity::from_definition(
            &definition,
            Some("KEPT".into()),
        ));
        let insert_handle = doc
            .add_entity(document::EntityType::Insert(Box::new(insert)))
            .unwrap();

        let _ = app.run_command_line("BLOCKREPLACE");
        let _ = app.feed_active_cmd("OLDBLOCK");
        let _ = app.feed_active_cmd("NEWBLOCK");
        let _ = app.feed_active_cmd("N");
        assert!(app.command_line.last_error.is_none(), "{}", out(&app));

        let doc = &app.tabs[i].scene.session.document;
        let Some(document::EntityType::Insert(insert)) = doc.get_entity(insert_handle) else {
            panic!("the reference is still there");
        };
        assert_eq!(insert.block_name, "NEWBLOCK");
        let mut tags: Vec<_> = insert
            .attributes
            .iter()
            .map(|attribute| attribute.tag.as_str())
            .collect();
        tags.sort_unstable();
        assert_eq!(tags, ["NEWONLY", "TAG"], "old-only tags are dropped");
        let tag = insert
            .attributes
            .iter()
            .find(|attribute| attribute.tag == "TAG")
            .unwrap();
        assert_eq!(tag.value, "KEPT");
        let new_only = insert
            .attributes
            .iter()
            .find(|attribute| attribute.tag == "NEWONLY")
            .unwrap();
        assert_eq!(new_only.value, "D");
    }
}
