use super::*;
use crate::app::plugin_host::HostSession;
use crate::app::OpenCADStudio;
use ocs_plugin_api::drawing::{OP_DRAWING_LAYERS, OP_DRAWING_READ, OP_DRAWING_WRITE};
use ocs_plugin_api::ops::{OpApply, OpItem, OpUndo, OpUndoMode, ReadGrant};

const PLUGIN: &str = "drawing.test";

struct Drawing {
    app: OpenCADStudio,
    grant: Option<ReadGrant>,
    _declared: crate::plugin::writes::TestDeclarationsGuard,
}

impl Drawing {
    fn new() -> Self {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        Self {
            app,
            grant: None,
            _declared: crate::plugin::writes::install_test_declarations(
                PLUGIN,
                r#"{"capabilities":["drawing.write@1"]}"#,
            ),
        }
    }

    fn invoke(&mut self, request: &OpRequest) -> Result<OpResponse, String> {
        let tab = self.app.active_tab;
        let mut host = HostSession::new(&mut self.app, tab);
        let mut context = OpContext { plugin_id: PLUGIN, session: &mut host };
        crate::plugin::ops::invoke(&mut context, request)
    }

    /// The answer of one read item, or the code it was refused with.
    fn ask(&mut self, op_id: &str, args: Value) -> Result<Value, String> {
        let request = OpRequest::new(1, op_id, 1, args.to_string());
        let mut grant = self.grant.take();
        let answer = ops::read_with_grant(|request| self.invoke(request), &mut grant, &request);
        self.grant = grant;
        outcomes(answer.expect("served")).remove(0)
    }

    fn read(&mut self, query: Value) -> DrawingPage {
        serde_json::from_value(self.ask(OP_DRAWING_READ, query).expect("a page")).unwrap()
    }

    fn object(&mut self, handle: &str) -> DrawingObject {
        self.read(json!({"handles": [handle], "xdata": ["*"]})).objects.remove(0)
    }

    fn write(&mut self, changes: &[Value]) -> Vec<Result<Value, String>> {
        let request = OpRequest {
            request_id: 1,
            op_id: OP_DRAWING_WRITE.to_owned(),
            undo: Some(OpUndo { label: "Test".to_owned(), mode: OpUndoMode::Auto }),
            apply: OpApply::AllOrNothing,
            items: changes
                .iter()
                .enumerate()
                .map(|(at, args)| OpItem { item_id: at as u32, args_json: args.to_string() })
                .collect(),
        };
        outcomes(self.invoke(&request).expect("served"))
    }

    fn create(&mut self, object: Value) -> String {
        let made = self.write(&[json!({ "create": object })]).remove(0);
        made.expect("made")["handle"].as_str().expect("a handle").to_owned()
    }

    fn count(&self) -> usize {
        self.app.tabs[self.app.active_tab].scene.session.document.entities().count()
    }
}

fn outcomes(answer: OpResponse) -> Vec<Result<Value, String>> {
    answer
        .results
        .into_iter()
        .map(|result| match result.outcome {
            OpItemOutcome::Applied { summary_json } => Ok(serde_json::from_str(&summary_json).unwrap()),
            OpItemOutcome::Rejected { code, .. } => Err(code),
        })
        .collect()
}

fn close(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => {
            (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-9
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| close(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(key, a)| b.get(key).is_some_and(|b| close(a, b)))
        }
        _ => a == b,
    }
}

/// Every shape comes back as it was written, also in a plane of its own, and
/// writing what was read changes nothing.
#[test]
fn shapes_are_read_as_they_were_written() {
    let mut drawing = Drawing::new();
    let tilted = json!([0.6, 0.0, 0.8]);
    let shapes = [
        json!({"kind":"point","at":[1.0,2.0,3.0]}),
        json!({"kind":"line","start":[500000.25,6900000.5,1.0],"end":[1.0,2.0,3.0]}),
        json!({"kind":"circle","center":[1.0,2.0,3.0],"radius":4.0,"normal":tilted}),
        json!({"kind":"arc","center":[1.0,2.0,3.0],"radius":4.0,"start_deg":30.0,"end_deg":200.0,"normal":tilted}),
        json!({"kind":"ellipse","center":[1.0,2.0,3.0],"major":[4.0,0.0,0.0],"ratio":0.5,"start_deg":0.0,"end_deg":90.0}),
        json!({"kind":"polyline","vertices":[[0.0,0.0,1.0,0.5,0.25],[5.0,0.0,0.0,0.0,0.0]],"closed":true,"elevation":2.0,"normal":tilted}),
        json!({"kind":"polyline3d","points":[[0.0,0.0,0.0],[1.0,2.0,3.0],[4.0,5.0,6.0]],"closed":false}),
        json!({"kind":"spline","degree":2,"control_points":[[0.0,0.0,0.0],[1.0,2.0,0.0],[3.0,0.0,0.0]],
               "knots":[0.0,0.0,0.0,1.0,1.0,1.0],"weights":[],"fit_points":[],"closed":false}),
        json!({"kind":"text","at":[1.0,2.0,3.0],"value":"Lamp","height":2.5,"rotation_deg":30.0,"style":"Standard",
               "anchor":"top_right","width_factor":0.8,"normal":tilted}),
        json!({"kind":"mtext","at":[1.0,2.0,3.0],"value":"a\\Pb","height":2.5,"width":40.0,"rotation_deg":30.0,
               "style":"Standard","anchor":"middle_center"}),
    ];
    for shape in shapes {
        let handle = drawing.create(json!({ "shape": shape }));
        let read = drawing.object(&handle);
        assert!(close(&json!(read.shape), &shape), "{} for {shape}", json!(read.shape));
        assert_eq!(read.space.as_deref(), Some("Model"));
        let again = drawing.write(&[json!({ "update": read })]).remove(0);
        assert_eq!(again.unwrap()["handle"], json!(handle));
        assert!(close(&json!(drawing.object(&handle)), &json!(read)), "{shape}");
    }
}

/// Properties and extended data are written with the object; an update leaves
/// what it does not name, and an empty list takes an application's data away.
#[test]
fn an_update_changes_only_what_it_names() {
    let mut drawing = Drawing::new();
    let made = drawing.write(&[
        json!({"layer": {"name": "Walls", "color": 3, "lineweight": 0.35}}),
        json!({"create": {
            "layer": "walls", "color": [10, 20, 30], "lineweight": 0.5, "linetype_scale": 2.0,
            "shape": {"kind": "line", "start": [0, 0, 0], "end": [1, 0, 0]},
            "xdata": {"MY_APP": [{"type": "text", "value": "a"}, {"type": "real", "value": 1.5}]},
        }}),
    ]);
    let handle = made[1].as_ref().unwrap()["handle"].as_str().unwrap().to_owned();
    let before = drawing.object(&handle);
    assert_eq!(before.layer.as_deref(), Some("Walls"), "the layer's own spelling");
    assert_eq!(before.xdata["MY_APP"].len(), 2);

    drawing.write(&[json!({"update": {"handle": handle, "color": "bylayer"}})]).remove(0).unwrap();
    let after = drawing.object(&handle);
    assert_eq!(after.color, Some(ObjectColor::Named(Inherited::ByLayer)));
    assert_eq!(DrawingObject { color: before.color, ..after }, before);

    drawing.write(&[json!({"update": {"handle": handle, "xdata": {"MY_APP": []}}})]).remove(0).unwrap();
    assert!(drawing.object(&handle).xdata.is_empty());

    let layers = drawing.ask(OP_DRAWING_LAYERS, json!({})).unwrap();
    let walls = layers["layers"].as_array().unwrap().iter().find(|l| l["name"] == "Walls").unwrap();
    assert_eq!((&walls["color"], &walls["lineweight"]), (&json!(3), &json!(0.35)));
}

/// One refused item keeps the whole request out, and a request is one undo.
#[test]
fn a_request_is_applied_whole_and_undone_at_once() {
    let mut drawing = Drawing::new();
    let line = json!({"create": {"shape": {"kind": "line", "start": [0, 0, 0], "end": [1, 0, 0]}}});
    for (bad, code) in [
        (json!({"create": {}}), "InvalidRequest"),
        (json!({"create": {"colour": 3, "shape": {"kind": "point", "at": [0, 0, 0]}}}), "InvalidRequest"),
        (json!({"create": {"layer": "None", "shape": {"kind": "point", "at": [0, 0, 0]}}}), "UnknownLayer"),
        (json!({"create": {"shape": {"kind": "block_ref", "block": "None", "at": [0, 0, 0]}}}), "UnknownBlock"),
        (json!({"create": {"shape": {"kind": "other", "type": "HATCH"}}}), "UnsupportedKind"),
        (json!({"create": {"shape": {"kind": "circle", "center": [0, 0, 0], "radius": 0}}}), "InvalidGeometry"),
        (json!({"erase": "FFFFFF"}), "UnknownHandle"),
    ] {
        let answers = drawing.write(&[line.clone(), bad.clone()]);
        assert_eq!(answers[1], Err(code.to_owned()), "{bad}");
        assert_eq!(answers[0], Err("NotApplied".to_owned()));
    }
    let empty = drawing.count();
    let made = drawing.write(&[line.clone(), line.clone(), line]);
    assert!(made.iter().all(Result::is_ok));
    assert_eq!(drawing.count(), empty + 3);
    let _ = drawing.app.run_command_line("U");
    assert_eq!(drawing.count(), empty);
}

/// Pages follow each other by handle, a long polyline comes and goes in
/// parts, and a filter finds what it names.
#[test]
fn many_objects_and_long_ones_are_read_in_parts() {
    let mut drawing = Drawing::new();
    let points = |from: usize, count: usize| -> Vec<Value> {
        (from..from + count).map(|x| json!([x, 0, 0])).collect()
    };
    let long = drawing.create(json!({"shape": {"kind": "polyline3d", "points": points(0, 500)}}));
    drawing.write(&[json!({"append_points": {"handle": long, "points": points(500, 300)}})]).remove(0).unwrap();
    let first = drawing.object(&long);
    assert_eq!((first.points_total, first.shape.unwrap().point_count()), (Some(800), Some(500)));
    let rest = drawing.read(json!({"handles": [long], "points_from": 500})).objects.remove(0);
    let Some(Shape::Polyline3D { points: rest, .. }) = rest.shape else { panic!("a 3D polyline") };
    assert_eq!((rest.len(), rest[299]), (300, [799.0, 0.0, 0.0]));

    let circle = |x: usize| json!({"create": {"shape": {"kind": "circle", "center": [x * 100, 50, 0], "radius": 1}}});
    drawing.write(&(0..7).map(circle).collect::<Vec<_>>());
    let mut seen = Vec::new();
    let mut after = Value::Null;
    loop {
        let page = drawing.read(json!({"kinds": ["circle"], "limit": 3, "after": after}));
        assert!(page.objects.len() <= 3);
        seen.extend(page.objects.into_iter().filter_map(|object| object.handle));
        match page.next {
            Some(next) => after = json!(next),
            None => break,
        }
    }
    let unique: std::collections::BTreeSet<&String> = seen.iter().collect();
    assert_eq!((seen.len(), unique.len()), (7, 7));
    let near = drawing.read(json!({"kinds": ["circle"], "bounds": [90, 0, 210, 100]}));
    assert_eq!(near.objects.len(), 2);
    assert_eq!(drawing.ask(OP_DRAWING_READ, json!({"space": "Nowhere"})), Err("UnknownSpace".to_owned()));
}

/// A block reference gets its block's attributes, and they go along when it
/// is placed again.
#[test]
fn a_block_reference_carries_its_attributes() {
    let mut drawing = Drawing::new();
    let i = drawing.app.active_tab;
    let mut tag = document::entities::AttributeDefinition::new("NO".into(), "No".into(), "0".into());
    tag.insertion_point = Vector3::new(1.0, 0.0, 0.0);
    drawing.app.tabs[i].scene.define_block_raw(
        "DOOR",
        Vector3::ZERO,
        vec![EntityType::AttributeDefinition(tag)],
    );
    let shape = |x: f64, value: &str| {
        json!({"kind": "block_ref", "block": "DOOR", "at": [x, 0.0, 0.0],
               "attributes": [{"tag": "NO", "value": value}]})
    };
    let handle = drawing.create(json!({ "shape": shape(10.0, "7") }));
    let attribute = |drawing: &Drawing| {
        let document = &drawing.app.tabs[i].scene.session.document;
        let Some(EntityType::Insert(insert)) = document.get_entity(handle_of(&handle).unwrap()) else {
            panic!("the reference")
        };
        (insert.attributes[0].get_value().to_owned(), insert.attributes[0].insertion_point.x)
    };
    let (value, x) = attribute(&drawing);
    assert_eq!(value, "7");
    assert!((x - 11.0).abs() < 1e-9, "{x}");
    drawing.write(&[json!({"update": {"handle": handle, "shape": shape(30.0, "8")}})]).remove(0).unwrap();
    let (value, x) = attribute(&drawing);
    assert_eq!(value, "8");
    assert!((x - 31.0).abs() < 1e-9, "{x}");
    let unknown = json!({"kind": "block_ref", "block": "DOOR", "at": [0, 0, 0], "attributes": [{"tag": "X", "value": "1"}]});
    assert_eq!(drawing.write(&[json!({"create": {"shape": unknown}})])[0], Err("UnknownAttribute".to_owned()));
}

/// Without the declared capability nothing is written.
#[test]
fn writing_needs_the_declared_capability() {
    let mut drawing = Drawing::new();
    let _none = crate::plugin::writes::install_test_declarations(PLUGIN, r#"{"capabilities":[]}"#);
    let point = json!({"create": {"shape": {"kind": "point", "at": [0, 0, 0]}}});
    let answers = drawing.write(&[point]);
    assert!(answers.iter().all(|answer| answer == &Err("WriteNotAllowed".to_owned())), "{answers:?}");
}
