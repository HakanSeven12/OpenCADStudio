use super::*;
use crate::app::plugin_host::HostSession;
use crate::app::OpenCADStudio;
use ocs_plugin_api::drawing::{OP_DRAWING_LAYERS, OP_DRAWING_READ, OP_DRAWING_RECORDS, OP_DRAWING_WRITE};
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
        json!({"kind":"mtext","at":[1.0,2.0,3.0],"value":"a","height":2.5,"width":0.0,"rotation_deg":0.0,
               "style":"Standard","anchor":"top_left","mask":{"on":true,"color":[1,2,3],"scale":1.25}}),
        json!({"kind":"mtext","at":[1.0,2.0,3.0],"value":"a","height":2.5,"width":0.0,"rotation_deg":0.0,
               "style":"Standard","anchor":"top_left","mask":{"on":true,"scale":1.5}}),
        json!({"kind":"hatch","loops":[[[0.0,0.0,0.0],[10.0,0.0,0.5],[10.0,10.0,0.0]],[[6.0,2.0,0.0],[8.0,2.0,0.0],[8.0,4.0,0.0]]],
               "pattern":"SOLID","lines":[],"scale":1.0,"angle_deg":0.0,"elevation":2.0,"normal":tilted}),
        json!({"kind":"hatch","loops":[[[0.0,0.0,0.0],[10.0,0.0,0.0],[10.0,10.0,0.0]]],"pattern":"OWN",
               "lines":[{"angle_deg":45.0,"base":[1.0,2.0],"offset":[0.0,3.0],"dashes":[2.0,-1.0,0.0]}],
               "scale":2.5,"angle_deg":30.0,"elevation":0.0}),
        json!({"kind":"mesh","vertices":[[0.0,0.0,0.0],[1.0,0.0,1.0],[1.0,1.0,2.0],[0.0,1.0,3.0]],"faces":[[0,1,2,3],[0,1,2]]}),
        json!({"kind":"face3d","corners":[[0.0,0.0,0.0],[1.0,0.0,1.0],[1.0,1.0,2.0]],"hidden_edges":[false,true,true]}),
        json!({"kind":"face3d","corners":[[0.0,0.0,0.0],[1.0,0.0,1.0],[1.0,1.0,2.0],[0.0,1.0,3.0]],"hidden_edges":[]}),
        json!({"kind":"solid","corners":[[0.0,0.0,5.0],[4.0,0.0,5.0],[4.0,3.0,5.0],[0.0,3.0,5.0]]}),
        json!({"kind":"solid","corners":[[0.0,0.0,5.0],[4.0,0.0,5.0],[4.0,3.0,5.0]]}),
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

/// A hatch that names a pattern gets its lines from the host, and a circle of
/// two vertices becomes a loop a drawing file takes.
#[test]
fn a_hatch_takes_the_lines_of_its_pattern() {
    let mut drawing = Drawing::new();
    let hatch = |pattern: &str| {
        json!({"create": {"transparency": 50, "shape": {"kind": "hatch", "pattern": pattern, "scale": 2,
            "loops": [[[0, 0, 1], [10, 0, 1]]]}}})
    };
    let made = drawing.write(&[hatch("ANSI31")]).remove(0).unwrap();
    let read = drawing.object(made["handle"].as_str().unwrap());
    assert_eq!(read.transparency, Some(ObjectTransparency::Percent(50.0)));
    let Some(Shape::Hatch { loops, lines, .. }) = &read.shape else { panic!("{:?}", read.shape) };
    assert!(!lines.is_empty());
    assert_eq!(loops[0].len(), 4);
    let radius = |v: &[f64; 3]| (v[0] - 5.0).hypot(v[1]);
    assert!(loops[0].iter().all(|v| (radius(v) - 5.0).abs() < 1e-9 && (v[2] - (std::f64::consts::PI / 8.0).tan()).abs() < 1e-9));
    assert_eq!(drawing.write(&[hatch("NO SUCH")]), [Err("UnknownPattern".to_owned())]);
}

/// A mesh and a hatch grow in parts, several to a request, and are read in
/// parts too.
#[test]
fn a_long_mesh_and_a_long_hatch_come_in_parts() {
    let mut drawing = Drawing::new();
    let row = |y: usize| (0..100).map(move |x| [x as f64, y as f64, 0.0]).collect::<Vec<_>>();
    let faces = |y: usize| -> Vec<[usize; 4]> {
        (0..99).map(|x| [y * 100 + x, y * 100 + x + 1, y * 100 + 101 + x, y * 100 + 100 + x]).collect()
    };
    let first = [row(0), row(1)].concat();
    let handle = drawing.create(json!({"shape": {"kind": "mesh", "vertices": first, "faces": faces(0)}}));
    let parts: Vec<Value> = (2..8)
        .map(|y| json!({"append_mesh": {"handle": handle, "vertices": row(y), "faces": faces(y - 1)}}))
        .collect();
    assert!(drawing.write(&parts).iter().all(Result::is_ok));
    let read = drawing.object(&handle);
    assert_eq!((read.points_total, read.shape.unwrap().point_count()), (Some(800 + 7 * 99), Some(800)));
    let rest = drawing.read(json!({"handles": [handle], "points_from": 800})).objects.remove(0);
    let Some(Shape::Mesh { vertices, faces: found }) = rest.shape else { panic!("a mesh") };
    assert_eq!((vertices.len(), found.len(), found[0].clone()), (0, 7 * 99, vec![0, 1, 101, 100]));
    let torn = json!({"append_mesh": {"handle": handle, "vertices": [], "faces": [[0, 1, 800]]}});
    assert_eq!(drawing.write(&[torn]), [Err("InvalidRequest".to_owned())]);

    let ring = |from: usize, to: usize| (from..to).map(|y| [(y % 2) as f64, y as f64]).collect::<Vec<_>>();
    let handle = drawing.create(json!({"shape": {"kind": "hatch", "loops": [ring(0, 400)]}}));
    let more = json!({"append_loops": {"handle": handle, "loops": [ring(400, 600), ring(700, 710)]}});
    drawing.write(&[more]).remove(0).unwrap();
    assert_eq!(drawing.object(&handle).points_total, Some(610));
    let rest = drawing.read(json!({"handles": [handle], "points_from": 500})).objects.remove(0);
    let Some(Shape::Hatch { loops, .. }) = rest.shape else { panic!("a hatch") };
    assert_eq!(loops.iter().map(Vec::len).collect::<Vec<_>>(), [100, 10]);
}

/// An image takes its size from its file, and a viewport stands on a layout.
#[test]
fn images_and_viewports_are_made_and_changed() {
    let mut drawing = Drawing::new();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("photo.png");
    image::RgbImage::new(20, 10).save(&file).unwrap();
    let file = file.to_string_lossy().into_owned();
    let picture = |file: &str, width: f64, fade: u8| {
        json!({"kind": "image", "file": file, "at": [5.0, 6.0, 0.0], "u": [width, 0.0, 0.0], "v": [0.0, 50.0, 0.0],
               "size_px": [20.0, 10.0], "fade": fade, "transparent": true})
    };
    let handle = drawing.create(json!({"shape": picture(&file, 100.0, 40)}));
    assert!(close(&json!(drawing.object(&handle).shape), &picture(&file, 100.0, 40)));
    drawing.write(&[json!({"update": {"handle": handle, "shape": picture(&file, 200.0, 0)}})]).remove(0).unwrap();
    assert!(close(&json!(drawing.object(&handle).shape), &picture(&file, 200.0, 0)));
    let gone = drawing.write(&[json!({"create": {"shape": picture("/no/such.png", 1.0, 0)}})]);
    assert_eq!(gone, [Err("UnreadableImage".to_owned())]);

    let view = |twist: f64, locked: bool| {
        json!({"kind": "viewport", "center": [100.0, 80.0, 0.0], "width": 120.0, "height": 60.0,
               "target": [1000.0, 2000.0, 0.0], "view_center": [0.0, 0.0], "view_height": 300.0,
               "twist_deg": twist, "locked": locked, "on": true})
    };
    let nowhere = json!({"create": {"shape": view(0.0, false)}});
    let model = json!({"create": {"space": "Model", "shape": view(0.0, false)}});
    assert_eq!(drawing.write(&[nowhere]), [Err("InvalidRequest".to_owned())]);
    assert_eq!(drawing.write(&[model]), [Err("InvalidRequest".to_owned())]);
    let handle = drawing.create(json!({"space": "Layout1", "shape": view(30.0, false)}));
    let read = drawing.object(&handle);
    assert_eq!(read.space.as_deref(), Some("Layout1"));
    assert!(close(&json!(read.shape), &view(30.0, false)), "{:?}", read.shape);
    drawing.write(&[json!({"update": {"handle": handle, "shape": view(0.0, true)}})]).remove(0).unwrap();
    assert!(close(&json!(drawing.object(&handle).shape), &view(0.0, true)));
}

/// Old polylines and polyface meshes are read by what they draw, and keep
/// their geometry.
#[test]
fn old_style_objects_are_read_by_what_they_draw() {
    use document::entities::{PolyfaceFace, PolyfaceMesh, PolyfaceVertex, Polyline2D, Vertex2D};
    let mut drawing = Drawing::new();
    let i = drawing.app.active_tab;
    let mut line = Polyline2D::new();
    line.smooth_surface = SmoothSurfaceType::QuadraticBSpline;
    for (x, control) in [(0.0, true), (1.0, false), (2.0, false), (3.0, true)] {
        let mut vertex = Vertex2D::new(Vector3::new(x, 0.0, 0.0));
        vertex.flags = if control { VertexFlags::SPLINE_CONTROL } else { VertexFlags::SPLINE_VERTEX };
        line.vertices.push(vertex);
    }
    let mut mesh = PolyfaceMesh::new();
    for x in 0..3 {
        mesh.vertices.push(PolyfaceVertex::new(Vector3::new(f64::from(x), f64::from(x * x), 0.0)));
    }
    mesh.faces.push(PolyfaceFace::triangle(1, -2, 3));
    let scene = &mut drawing.app.tabs[i].scene;
    let line = hex(scene.add_entity(EntityType::Polyline2D(Box::new(line))));
    let mesh = hex(scene.add_entity(EntityType::PolyfaceMesh(Box::new(mesh))));
    let Some(Shape::Polyline { vertices, .. }) = drawing.object(&line).shape else { panic!("a polyline") };
    assert_eq!(vertices.iter().map(|v| v[0]).collect::<Vec<_>>(), [1.0, 2.0]);
    let read = drawing.object(&mesh);
    let Some(Shape::Mesh { vertices, faces }) = &read.shape else { panic!("a mesh") };
    assert_eq!((vertices.len(), faces.as_slice()), (3, &[vec![0, 1, 2]][..]));
    drawing.write(&[json!({"update": read})]).remove(0).expect("what was read");
    let other = json!({"kind": "mesh", "vertices": [[0, 0, 0], [1, 0, 0], [0, 1, 0]], "faces": [[0, 1, 2]]});
    let refused = drawing.write(&[json!({"update": {"handle": mesh, "shape": other}})]);
    assert_eq!(refused, [Err("UnsupportedKind".to_owned())]);
}

/// Records are written several at once as one undo step, go on, are listed
/// and read in parts, and go away.
#[test]
fn records_are_kept_in_the_drawing() {
    let mut drawing = Drawing::new();
    let entries = json!([
        {"code": 1, "type": "text", "value": "Ação"}, {"code": 40, "type": "real", "value": 1.5},
        {"code": 70, "type": "int16", "value": -3}, {"code": 90, "type": "int32", "value": 70000},
        {"code": 160, "type": "int64", "value": 5_000_000_000i64}, {"code": 280, "type": "byte", "value": 200},
        {"code": 290, "type": "bool", "value": true}, {"code": 330, "type": "handle", "value": "1F"},
        {"code": 10, "type": "point", "value": [1.0, 2.0, 3.0]}, {"code": 310, "type": "bytes", "value": [1, 2, 255]},
    ]);
    let record = |name: &str, entries: &Value| json!({"path": ["MY_APP", "Roads"], "name": name, "entries": entries});
    let read = |drawing: &mut Drawing, query: Value| -> RecordPage {
        serde_json::from_value(drawing.ask(OP_DRAWING_RECORDS, query).expect("a page")).unwrap()
    };
    let all = json!({"path": ["my_app", "roads"]});
    assert!(read(&mut drawing, all.clone()).records.is_empty());
    let tail = json!([{"code": 1, "type": "text", "value": "end"}]);
    let made = drawing.write(&[
        json!({"record": record("B", &entries)}),
        json!({"record": record("A", &tail)}),
        json!({"append_record": record("b", &tail)}),
    ]);
    assert!(made.iter().all(Result::is_ok), "{made:?}");
    let page = read(&mut drawing, all.clone());
    assert_eq!(page.records.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["A", "B"]);
    let mut wanted = entries.as_array().unwrap().clone();
    wanted.extend(tail.as_array().unwrap().clone());
    assert_eq!(json!(page.records[1].entries), json!(wanted));
    assert_eq!(read(&mut drawing, json!({"path": ["MY_APP"]})).dictionaries, ["Roads"]);
    let names = read(&mut drawing, json!({"path": ["MY_APP", "Roads"], "list_only": true, "after": "A"}));
    assert_eq!((names.records.len(), names.records[0].entries.len()), (1, 0));

    for (bad, code) in [
        (json!({"record": record("C", &json!([{"code": 40, "type": "text", "value": "a"}]))}), "InvalidRequest"),
        (json!({"record": record("C", &json!([{"code": 5, "type": "text", "value": "a"}]))}), "InvalidRequest"),
        (json!({"record": record("C/D", &tail)}), "InvalidRequest"),
        (json!({"append_record": record("C", &tail)}), "UnknownRecord"),
        (json!({"erase_record": {"path": [], "name": "MY_APP"}}), "NameTaken"),
    ] {
        let answers = drawing.write(&[json!({"record": record("A", &entries)}), bad.clone()]);
        assert_eq!(answers[1], Err(code.to_owned()), "{bad}");
    }
    assert_eq!(read(&mut drawing, all.clone()).records[0].entries.len(), 1, "nothing was applied");

    // 200 texts of 500 letters are more than one answer.
    let long: Vec<Value> = (0..100).map(|n| json!({"code": 1, "type": "text", "value": format!("{n:0>500}")})).collect();
    drawing.write(&[json!({"record": record("A", &json!(long))})]).remove(0).unwrap();
    drawing.write(&[json!({"append_record": record("A", &json!(long))})]).remove(0).unwrap();
    let page = read(&mut drawing, all.clone());
    let part = &page.records[0];
    assert_eq!((page.records.len(), part.entries_total, page.next.as_deref()), (1, Some(200), Some("A")));
    let have = part.entries.len();
    assert!((50..200).contains(&have));
    let rest = read(&mut drawing, json!({"path": ["MY_APP", "Roads"], "names": ["A"], "entries_from": have}));
    assert_eq!((rest.records[0].entries.len(), rest.next), (200 - have, None));

    drawing.write(&[json!({"erase_record": {"path": ["MY_APP", "Roads"], "name": "A"}})]).remove(0).unwrap();
    assert_eq!(read(&mut drawing, all.clone()).records.len(), 1);
    for _ in 0..3 {
        let _ = drawing.app.run_command_line("U");
    }
    assert_eq!(read(&mut drawing, all.clone()).records[0].entries.len(), 1, "back to the first request");
    let _ = drawing.app.run_command_line("U");
    assert!(read(&mut drawing, all).records.is_empty(), "one step for the whole request");
}

/// What a plugin needs when an object is pasted from another drawing: the
/// records it left there, read without going there.
#[test]
fn records_of_another_open_drawing_are_read_from_this_one() {
    let mut drawing = Drawing::new();
    let mark = |text: &str| json!([{"code": 1, "type": "text", "value": text}]);
    let line = json!({"kind": "polyline", "vertices": [[0, 0], [5, 5]]});
    let object = drawing.create(json!({"shape": line, "records": [{"name": "mark", "entries": mark("on the line")}]}));
    let own = |text: &str| json!({"record": {"path": ["MY_APP"], "name": "road", "entries": mark(text)}});
    drawing.write(&[own("the road there")]).remove(0).unwrap();
    let there = drawing.app.tabs[drawing.app.active_tab].id;

    let _ = drawing.app.update(crate::app::Message::Tab(crate::ui::messages::TabMsg::New));
    drawing.grant = None;
    let here = drawing.app.active_tab;
    assert_ne!(drawing.app.tabs[here].id, there);
    drawing.write(&[own("the road here")]).remove(0).unwrap();
    let page = |answer: Result<Value, String>| -> RecordPage { serde_json::from_value(answer.expect("a page")).unwrap() };
    for (query, wanted) in [
        (json!({"path": ["MY_APP"]}), "the road here"),
        (json!({"tab_id": drawing.app.tabs[here].id, "path": ["MY_APP"]}), "the road here"),
        (json!({"tab_id": there, "path": ["MY_APP"]}), "the road there"),
    ] {
        assert_eq!(json!(page(drawing.ask(OP_DRAWING_RECORDS, query)).records[0].entries), mark(wanted));
    }
    let of = page(drawing.ask(OP_DRAWING_RECORDS, json!({"tab_id": there, "owner": object})));
    assert_eq!(json!(of.records[0].entries), mark("on the line"));

    assert_eq!(drawing.app.active_tab, here, "nobody went there");
    let closed = drawing.ask(OP_DRAWING_RECORDS, json!({"tab_id": u64::MAX, "path": []}));
    assert_eq!(closed, Err("UnknownDrawing".to_owned()));
}

/// An object's own records (#5783): written with a new object and a changed
/// one, on their own by its handle, undone with the rest, and kept by a file.
#[test]
fn an_object_keeps_records_of_its_own() {
    let mut drawing = Drawing::new();
    let app = json!({"name": "my.app", "entries": [{"code": 90, "type": "int32", "value": 10}]});
    let mark = |text: &str| json!({"name": "my.mark", "entries": [{"code": 1, "type": "text", "value": text}]});
    let of = |record: Value, owner: &str| {
        let mut record = record;
        record["owner"] = json!(owner);
        record
    };
    // Both vertices in one place, as a level mark at zero has them.
    let line = json!({"kind": "polyline", "vertices": [[5, 5], [5, 5]]});
    let xdata = json!({"MY.APP": [{"type": "int16", "value": 1}]});
    let texts = |drawing: &mut Drawing, owner: &str| -> Vec<Value> {
        let page = drawing.ask(OP_DRAWING_RECORDS, json!({"owner": owner})).expect("a page");
        let page: RecordPage = serde_json::from_value(page).unwrap();
        assert!(page.records.iter().all(|record| record.owner.as_deref() == Some(owner)));
        page.records.iter().map(|record| json!(record.entries[0].value)["value"].clone()).collect()
    };

    // Two new objects of one request, each with the same two names.
    let made = drawing.write(&[
        json!({"create": {"shape": line, "xdata": xdata, "records": [app, mark("a")]}}),
        json!({"create": {"shape": line, "records": [app, mark("b")]}}),
        json!({"create": {"shape": line}}),
    ]);
    let made: Vec<String> =
        made.into_iter().map(|made| made.unwrap()["handle"].as_str().unwrap().to_owned()).collect();
    let [a, b, plain] = [&made[0], &made[1], &made[2]].map(String::as_str);
    assert_eq!(texts(&mut drawing, a), [json!(10), json!("a")]);
    assert_eq!(texts(&mut drawing, b), [json!(10), json!("b")]);
    assert!(texts(&mut drawing, plain).is_empty(), "no dictionary, no records");
    let root: RecordPage =
        serde_json::from_value(drawing.ask(OP_DRAWING_RECORDS, json!({})).unwrap()).unwrap();
    assert!(root.records.iter().all(|record| record.name != "my.mark"), "not the drawing's");

    // Several objects change in one step; what is not named stays.
    let before = drawing.object(a);
    let answers = drawing.write(&[
        json!({"update": {"handle": a, "layer": "0", "records": [mark("a2")]}}),
        json!({"record": of(mark("b2"), b)}),
        json!({"append_record": of(mark("more"), b)}),
        json!({"record": of(mark("c"), plain)}),
    ]);
    assert!(answers.iter().all(Result::is_ok), "{answers:?}");
    assert_eq!(texts(&mut drawing, a), [json!(10), json!("a2")]);
    assert_eq!(texts(&mut drawing, b), [json!(10), json!("b2")]);
    assert_eq!(texts(&mut drawing, plain), [json!("c")]);
    assert_eq!(drawing.object(a), before, "its shape and extended data");

    // A refused item leaves every record as it was.
    for (bad, code) in [
        (json!({"record": of(mark("x"), "FFFFF")}), "UnknownHandle"),
        (json!({"append_record": of(json!({"name": "other", "entries": app["entries"]}), a)}), "UnknownRecord"),
        (json!({"create": {"shape": line, "records": [of(mark("x"), a)]}}), "InvalidRequest"),
    ] {
        let answers = drawing.write(&[json!({"record": of(mark("x"), a)}), bad.clone()]);
        assert_eq!(answers[1], Err(code.to_owned()), "{bad}");
    }
    assert_eq!(drawing.ask(OP_DRAWING_RECORDS, json!({"owner": "FFFFF"})), Err("UnknownHandle".to_owned()));
    let locked = drawing.write(&[json!({"layer": {"name": "Shut", "locked": true}})]);
    assert!(locked[0].is_ok(), "{locked:?}");
    let shut = drawing.write(&[json!({"create": {"shape": line, "layer": "Shut", "records": [app]}})]);
    assert_eq!(shut, [Err("LockedLayer".to_owned())]);
    let _ = drawing.app.run_command_line("U");
    assert_eq!(texts(&mut drawing, a), [json!(10), json!("a2")], "nothing of the refused requests");

    // The file keeps them under the object, in both formats.
    let i = drawing.app.active_tab;
    let folder = tempfile::tempdir().unwrap();
    for name in ["marks.dwg", "marks.dxf"] {
        let path = folder.path().join(name);
        crate::io::save(&drawing.app.tabs[i].scene.session.document, &path).unwrap();
        let read = crate::io::load_file(&path).unwrap();
        let handle = handle_of(a).unwrap();
        let entity = read.get_entity(handle).expect("the line keeps its handle");
        let EntityType::LwPolyline(line) = entity else { panic!("a polyline") };
        assert_eq!(line.vertices.len(), 2, "{name}");
        assert!(entity.common().extended_data.get_record("MY.APP").is_some(), "{name}");
        let root = read.objects.get(&record_root(&read, handle).expect("its dictionary"));
        let Some(ObjectType::Dictionary(root)) = root else { panic!("a dictionary") };
        assert_eq!(root.owner, handle, "{name}");
        let Some(ObjectType::XRecord(mark)) = read.objects.get(&root.get("my.mark").unwrap()) else {
            panic!("a record")
        };
        assert_eq!(mark.entries[0].code, 1, "{name}");
        assert_eq!(mark.entries[0].value, XRecordValue::String("a2".into()), "{name}");
    }

    // One undo for the change of three objects, one for making them.
    let _ = drawing.app.run_command_line("U");
    assert_eq!(texts(&mut drawing, a), [json!(10), json!("a")]);
    assert_eq!(texts(&mut drawing, b), [json!(10), json!("b")]);
    assert!(texts(&mut drawing, plain).is_empty());
    let again = drawing.write(&[json!({"record": of(mark("d"), plain)})]);
    assert!(again[0].is_ok(), "{again:?}");
    assert_eq!(texts(&mut drawing, plain), [json!("d")], "a dictionary taken back is made anew");
    let gone = drawing.write(&[json!({"erase_record": {"owner": plain, "path": [], "name": "MY.MARK"}})]);
    assert!(gone[0].is_ok(), "{gone:?}");
    assert!(texts(&mut drawing, plain).is_empty());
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

/// An object goes to the space it names, whichever one is current; without a
/// name it goes to the current one (#6069).
#[test]
fn an_object_is_made_in_the_space_it_names() {
    for (from, viewport) in [("Model", false), ("Layout1", false), ("Layout1", true)] {
        let mut drawing = Drawing::new();
        let tab = drawing.app.active_tab;
        let switch = |app: &mut OpenCADStudio, to: &str| {
            let _ = app.update(crate::app::Message::Layout(crate::ui::messages::LayoutMsg::Switch(to.to_owned())));
        };
        switch(&mut drawing.app, "Layout1");
        let _ = drawing.app.run_command_line("MVIEW 10,10 100,100");
        if viewport {
            let _ = drawing.app.run_command_line("MSPACE");
        } else {
            switch(&mut drawing.app, from);
        }
        let session = &drawing.app.tabs[tab].scene.session;
        assert_eq!((session.current_layout.as_str(), session.active_viewport.is_some()), (from, viewport));
        let model = drawing.app.tabs[tab].scene.model_space_block_handle();

        let line = |space: Option<&str>| {
            let mut object = json!({"shape": {"kind": "line", "start": [0, 0, 0], "end": [1, 0, 0]}});
            if let Some(space) = space {
                object["space"] = json!(space);
            }
            json!({ "create": object })
        };
        let current = if viewport { "Model" } else { from };
        let empty = drawing.count();
        let made = drawing.write(&[line(Some("Model")), line(Some("Layout1")), line(None)]);
        let handles: Vec<String> = made.into_iter().map(|m| m.unwrap()["handle"].as_str().unwrap().to_owned()).collect();
        let spaces = |drawing: &mut Drawing| -> Vec<Option<String>> { handles.iter().map(|h| drawing.object(h).space).collect() };
        let asked = ["Model", "Layout1", current].map(|space| Some(space.to_owned()));
        assert_eq!(spaces(&mut drawing), asked, "{from} {viewport}");
        let _ = drawing.app.run_command_line("U");
        assert_eq!(drawing.count(), empty);
        let _ = drawing.app.run_command_line("REDO");
        assert_eq!(spaces(&mut drawing), asked, "{from} {viewport}: after redo");

        // The same with the owner on the entity itself, one by one and together.
        let mut host = HostSession::new(&mut drawing.app, tab);
        let line = || {
            let mut line = document::entities::Line::default();
            line.end.x = 1.0;
            line.common.owner_handle = model;
            EntityType::Line(line)
        };
        let mut made = host.add_entities(vec![line(), line()]);
        made.push(host.add_entity(line()));
        for handle in made {
            assert_eq!(host.document().get_entity(handle).unwrap().common().owner_handle, model, "{from} {viewport}");
        }
        assert_eq!(drawing.app.tabs[tab].scene.session.current_layout, from, "the layout stays");
    }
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
        vec![EntityType::AttributeDefinition(Box::new(tag))],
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
