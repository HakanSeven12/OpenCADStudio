use crate::app::OpenCADStudio;
use document::entities::Line;
use document::types::Vector3;

fn sort_entries(app: &OpenCADStudio) -> std::collections::HashMap<u64, u64> {
    app.tabs[app.active_tab]
        .scene
        .session.document
        .objects
        .values()
        .filter_map(|obj| match obj {
            document::objects::ObjectType::SortEntitiesTable(t) => Some(t),
            _ => None,
        })
        .flat_map(|t| t.entries().map(|e| (e.entity_handle.value(), e.sort_handle.value())))
        .collect()
}

fn fresh_line(app: &mut OpenCADStudio, x: f64) -> document::Handle {
    app.tabs[app.active_tab].scene.add_entity(
        document::EntityType::Line(Line::from_points(
            Vector3::new(x, 0.0, 0.0),
            Vector3::new(x, 10.0, 0.0),
        )),
    )
}

/// When several overlapping objects are copied, the copies must keep
/// the original objects' drawing order: whatever was behind stays
/// behind, whatever was in front stays in front.
#[test]
fn copying_multiple_overlapping_objects_preserves_their_order() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let a = fresh_line(&mut app, 0.0);
    let b = fresh_line(&mut app, 5.0);
    let c = fresh_line(&mut app, 10.0);
    let i = app.active_tab;

    // Reverse the automatic handle order: send B behind A, keep C where it is.
    app.tabs[i].scene.select_entities(&[b]);
    let _ = app.run_command_line("DRAWORDER BACK");

    eprintln!("before copy table: {:?}", sort_entries(&app));

    app.tabs[i].scene.select_entities(&[a, b, c]);
    let _ = app.run_command_line("COPY");
    let _ = app.feed_script_line("0,0");
    let _ = app.feed_script_line("100,0");
    let _ = app.feed_script_line("");

    let entries = sort_entries(&app);
    eprintln!("after copy table:  {:?}", entries);
    let eff = |h: document::Handle| {
        entries
            .get(&h.value())
            .copied()
            .unwrap_or(h.value())
    };
    let line_starts: Vec<(document::Handle, f64)> = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter_map(|e| match e {
            document::EntityType::Line(l) => Some((e.common().handle, l.start.x)),
            _ => None,
        })
        .collect();
    let by_x = |x: f64| {
        line_starts
            .iter()
            .find(|(_, start)| (start - x).abs() < 1e-9)
            .map(|(h, _)| *h)
            .expect("a line at that offset")
    };
    // The right-most copies correspond to the five source positions.
    let copy_of = |source: document::Handle| {
        let x = line_starts.iter().find(|(h, _)| *h == source).map(|(_, x)| *x).unwrap();
        by_x(x + 100.0)
    };
    let cp_a = copy_of(a);
    let cp_b = copy_of(b);
    let cp_c = copy_of(c);
    eprintln!(
        "source effs: a={} b={} c={}  copies: a={} b={} c={}",
        eff(a), eff(b), eff(c), eff(cp_a), eff(cp_b), eff(cp_c)
    );
    // The source order itself: B behind A behind C.
    assert!(eff(b) < eff(a), "B stays behind A");
    assert!(eff(a) < eff(c), "A stays behind C");
    // And the copies replicate it.
    assert!(eff(cp_b) < eff(cp_a), "the copy of B must stay behind the copy of A");
    assert!(eff(cp_a) < eff(cp_c), "the copy of A must stay behind the copy of C");
}
