
#[cfg(test)]
mod sweep_path_end_tests {
    use crate::app::OpenCADStudio;
    use crate::command::CmdResult;
    use document::entities::{LwPolyline, LwVertex};
    use document::types::Vector2;

    /// Picked near its far end, a path is swept from that end. A path whose
    /// start lies farther from the world origin than its end used to fail.
    #[test]
    fn sweep_from_the_picked_end_of_a_bent_path() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut hexagon = LwPolyline::new();
        for k in 0..6 {
            let a = (60.0 * k as f64).to_radians();
            hexagon
                .vertices
                .push(LwVertex::new(Vector2::new(5.0 * a.cos(), 5.0 * a.sin())));
        }
        hexagon.is_closed = true;
        let profile = app.tabs[i]
            .scene
            .add_entity(document::EntityType::LwPolyline(hexagon));
        let mut path = LwPolyline::new();
        path.vertices.push(LwVertex::new(Vector2::new(20.0, 0.0)));
        path.vertices.push(LwVertex::with_bulge(
            Vector2::new(60.0, 0.0),
            22.5f64.to_radians().tan(),
        ));
        path.vertices.push(LwVertex::new(Vector2::new(80.0, 20.0)));
        path.vertices.push(LwVertex::new(Vector2::new(80.0, 60.0)));
        let path = app.tabs[i]
            .scene
            .add_entity(document::EntityType::LwPolyline(path));
        let options = crate::command::SweepOptions {
            path_pick: Some(glam::DVec3::new(80.0, 40.0, 0.0)),
            ..crate::command::SweepOptions::default()
        };
        let _ = app.apply_cmd_result(CmdResult::Edit(crate::command::result::DocumentEdit::SweepEntities {
            handles: vec![profile],
            path_handle: path,
            mode: crate::command::ExtrudeMode::Solid,
            options,
            color: [1.0; 4],
            expressions: [None, None],
        }));
        let swept = app.tabs[i]
            .scene
            .session.document
            .entities()
            .any(|entity| matches!(entity, document::EntityType::Solid3D(_)));
        assert!(swept, "the sweep from the picked end makes a solid");
    }

    /// A helix is a path of many knot spans: swept as one curve, not as one
    /// copy of the whole helix per span (#5116).
    #[test]
    fn sweep_along_a_helix() {
        use ocs_geom::space::{HelixCurve, HelixDirection};
        let curve = HelixCurve {
            base_center: [0.0, 0.0, 0.0],
            axis_direction: [0.0, 0.0, 1.0],
            start_direction: [1.0, 0.0, 0.0],
            base_radius: 5.0,
            top_radius: 5.0,
            height: 10.0,
            turns: 3.0,
            direction: HelixDirection::CounterClockwise,
        };
        let nurbs = curve.nurbs().unwrap();
        let mut helix = document::entities::Helix::new();
        helix.spline.degree = nurbs.degree() as i32;
        helix.spline.knots = nurbs.knots().to_vec();
        helix.spline.control_points = nurbs
            .control_points()
            .iter()
            .map(|p| document::types::Vector3::new(p[0], p[1], p[2]))
            .collect();
        helix.spline.flags.rational = nurbs.is_rational();
        if helix.spline.flags.rational {
            helix.spline.weights = nurbs.weights().to_vec();
        }
        for mode in [crate::command::ExtrudeMode::Solid, crate::command::ExtrudeMode::Surface] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            let mut circle = document::Circle::new();
            circle.radius = 0.5;
            circle.center = document::types::Vector3::new(20.0, 0.0, 0.0);
            let profile = app.tabs[i].scene.add_entity(document::EntityType::Circle(circle));
            let path = app.tabs[i]
                .scene
                .add_entity(document::EntityType::Helix(Box::new(helix.clone())));
            let _ = app.apply_cmd_result(CmdResult::Edit(crate::command::result::DocumentEdit::SweepEntities {
                handles: vec![profile],
                path_handle: path,
                mode,
                options: crate::command::SweepOptions::default(),
                color: [1.0; 4],
                expressions: [None, None],
            }));
            let swept = app.tabs[i].scene.session.document.entities().any(|entity| {
                matches!(entity, document::EntityType::Solid3D(_) | document::EntityType::Surface(_))
            });
            assert!(swept, "{mode:?} along a helix");
        }
    }

    /// A closed spline that rises and falls is swept along a line with its own
    /// shape, as a surface, and the command says why it is no solid (#6232).
    #[test]
    fn sweep_a_closed_spline_that_is_not_flat() {
        use document::types::Vector3;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut spline = document::entities::Spline::new();
        spline.degree = 3;
        spline.fit_points = (0..8)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 8.0;
                Vector3::new(10.0 * a.cos(), 6.0 * a.sin(), 2.0 * (2.0 * a).sin())
            })
            .collect();
        spline.flags.closed = true;
        spline.flags.periodic = true;
        let profile = app.tabs[i].scene.add_entity(document::EntityType::Spline(Box::new(spline)));
        let line = document::Line::from_points(Vector3::new(50.0, 0.0, 0.0), Vector3::new(50.0, 0.0, 30.0));
        let path = app.tabs[i].scene.add_entity(document::EntityType::Line(line));
        let _ = app.apply_cmd_result(CmdResult::Edit(crate::command::result::DocumentEdit::SweepEntities {
            handles: vec![profile],
            path_handle: path,
            mode: crate::command::ExtrudeMode::Solid,
            options: crate::command::SweepOptions::default(),
            color: [1.0; 4],
            expressions: [None, None],
        }));
        let swept = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find(|entity| matches!(entity, document::EntityType::Surface(_)))
            .map(|entity| entity.common().handle)
            .expect("a swept surface");
        let body = &app.tabs[i].scene.models.solid_models[&swept];
        let (low, high) = ocs_solid::model::bounds(body).unwrap();
        assert!(high[2] - low[2] > 33.0, "the profile keeps its heights: {low:?} {high:?}");
        assert!(app.command_line.history.iter().any(|entry| entry.text.contains("not flat")));
    }
}

#[cfg(test)]
mod planesurf_tests {
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::command_line::CommandLineMsg;

    /// Enter, the objects, Enter: PLANESURF makes a surface of them and ends
    /// (#6232).
    #[test]
    fn planesurf_of_selected_objects() {
        use document::types::Vector3;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut spline = document::entities::Spline::new();
        spline.degree = 3;
        // Upright, closed, with a periodic spline's knots.
        let at = |k: usize| {
            let a = std::f64::consts::TAU * (k % 8) as f64 / 8.0;
            Vector3::new(8.0 * a.cos(), 0.0, 8.0 * a.sin())
        };
        spline.control_points = (0..11).map(at).collect();
        spline.knots = (0..15).map(|k| k as f64).collect();
        spline.flags.closed = true;
        spline.flags.periodic = true;
        app.tabs[i].scene.add_entity(document::EntityType::Spline(Box::new(spline)));
        for line in ["PLANESURF", "", "ALL", ""] {
            let _ = app.update(Message::CommandInput(line.to_string()));
            let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        }
        let surfaces = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Surface(_)))
            .count();
        assert_eq!(surfaces, 1);
        assert!(app.tabs[i].active_cmd.is_none(), "the command ends");
    }
}
