//! Rules a Python plugin meets over IPC.

use super::*;

#[test]
fn audit_python_ole2frame_creation_rules_over_real_ipc() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let dir = std::env::temp_dir();
    let png = dir.join("ocs_ole_rules.png");
    let jpeg = dir.join("ocs_ole_rules.jpg");
    let tiff = dir.join("ocs_ole_rules.tif");
    let text = dir.join("ocs_ole_rules.txt");
    let picture = image::RgbImage::from_pixel(8, 4, image::Rgb([200, 40, 40]));
    picture.save(&png).unwrap();
    picture.save(&jpeg).unwrap();
    picture.save(&tiff).unwrap();
    std::fs::write(&text, "not a picture").unwrap();
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let process = ocs_plugin_api::process::PluginProcess::spawn(
        std::path::Path::new(&plugin_path),
        &mut host,
        crate::plugin::v4_support::notification_handler(),
        None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
    )
    .unwrap();
    let dispatch = |host: &mut HostSession<'_>, command: &str| {
        assert!(
            process
                .dispatch(host, command, &mut |_| {})
                .expect("Python dispatch")
        );
    };
    let last = |host: &HostSession<'_>| host.app.command_line.history.last().unwrap().text.clone();
    let frames = |host: &HostSession<'_>| {
        host.document()
            .entities()
            .filter(|e| matches!(e, EntityType::Ole2Frame(_)))
            .count()
    };
    let picture_len = |host: &HostSession<'_>, index: usize| {
        let mut all: Vec<_> = host
            .document()
            .entities()
            .filter_map(|e| match e {
                EntityType::Ole2Frame(f) => Some(f.clone()),
                _ => None,
            })
            .collect();
        all.sort_by_key(|f| f.common.handle.value());
        match document::entities::extract_presentation(&all[index].encoded_payload()) {
            Some(document::entities::OlePresentation::Raster(bytes)) => bytes,
            other => panic!("no embedded raster: {other:?}"),
        }
    };
    let embed = |file: &std::path::Path, extra: &str| {
        format!(
            "PY_EVAL ocs.active_document.embed_picture({:?}, origin=(1, 2, 3), width=16{extra}).handle",
            file.display().to_string()
        )
    };

    // C: PNG and JPEG are stored as read, a TIFF is re-encoded as PNG, and
    // the frame keeps the picture's 2:1 aspect and the requested layer.
    dispatch(&mut host, &embed(&png, ", layer='PICTURES'"));
    dispatch(&mut host, &embed(&jpeg, ""));
    dispatch(&mut host, &embed(&tiff, ""));
    {
        let task = host.app.take_plugin_embed_picture_tasks();
        host.app.drive_headless_task(task).unwrap();
    }
    assert_eq!(frames(&host), 3, "{}", last(&host));
    assert_eq!(
        picture_len(&host, 0),
        std::fs::read(&png).unwrap(),
        "PNG is stored as read"
    );
    assert_eq!(
        picture_len(&host, 1),
        std::fs::read(&jpeg).unwrap(),
        "JPEG is stored as read"
    );
    assert_eq!(
        &picture_len(&host, 2)[..4],
        b"\x89PNG",
        "TIFF is re-encoded as PNG"
    );
    let mut all: Vec<_> = host
        .document()
        .entities()
        .filter_map(|e| match e {
            EntityType::Ole2Frame(f) => Some(f.clone()),
            _ => None,
        })
        .collect();
    all.sort_by_key(|f| f.common.handle.value());
    assert_eq!(
        (all[0].common.layer.as_str(), all[1].common.layer.as_str()),
        ("PICTURES", "0")
    );
    let frame = &all[0];
    assert!(
        (frame.lower_right_corner.x - frame.upper_left_corner.x - 16.0).abs() < 1e-9,
        "width 16"
    );
    assert!(
        (frame.upper_left_corner.y - frame.lower_right_corner.y - 8.0).abs() < 1e-9,
        "height 8 keeps the 2:1 aspect"
    );
    assert!(
        (frame.lower_right_corner.y - 2.0).abs() < 1e-9
            && (frame.upper_left_corner.x - 1.0).abs() < 1e-9,
        "origin is the bottom-left corner"
    );

    // V: synchronous argument/creation refusals change nothing and record no undo step;
    // unreadable picture files fail asynchronously on the worker, reporting on the command line.
    let undo = host.app.tabs[0].history.undo_stack.len();
    let missing = dir.join("ocs_ole_rules_missing.png");
    for (command, message) in [
            (embed(&png, ", layer=''"), "layer name is empty"),
            (embed(&png, "").replace("width=16", "width=0"), "must be finite and greater than zero"),
            (embed(&png, "").replace("origin=(1, 2, 3)", "origin=(float('nan'), 0, 0)"), "must be finite"),
            ("ocs.embed_picture('x.png', [1.0], 5.0, None)".to_string(), "origin needs 3 numbers"),
            ("ocs.active_document.create_entity('Ole2Frame', upper_left_corner=(0, 0, 0), lower_right_corner=(1, 1, 0))".to_string(), "doc.embed_picture"),
        ] {
            dispatch(&mut host, &format!("PY_EVAL {}", command.trim_start_matches("PY_EVAL ")));
            assert!(last(&host).contains(message), "{command}: {}", last(&host));
        }
    assert_eq!(frames(&host), 3);
    assert_eq!(
        host.app.tabs[0].history.undo_stack.len(),
        undo,
        "refusals record no undo step"
    );
    for (command, message) in [
        (embed(&missing, ""), "cannot read the picture"),
        (embed(&text, ""), "cannot read the picture"),
    ] {
        dispatch(&mut host, &format!("PY_EVAL {}", command.trim_start_matches("PY_EVAL ")));
        let task = host.app.take_plugin_embed_picture_tasks();
        host.app.drive_headless_task(task).unwrap();
        assert!(last(&host).contains(message), "{command}: {}", last(&host));
    }
    assert_eq!(frames(&host), 5);
    for file in [&png, &jpeg, &tiff, &text] {
        let _ = std::fs::remove_file(file);
    }
}

#[test]
fn audit_python_viewport_ids_and_scale_over_real_ipc() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let paper = host
        .document()
        .block_records
        .iter()
        .find(|r| r.is_paper_space())
        .map(|r| r.handle)
        .unwrap();
    let layout = host
        .document()
        .objects
        .values()
        .find_map(|o| match o {
            document::objects::ObjectType::Layout(l) if l.block_record == paper => {
                Some(l.name.clone())
            }
            _ => None,
        })
        .unwrap();
    host.app.tabs[0].scene.set_current_layout(layout);
    let process = ocs_plugin_api::process::PluginProcess::spawn(
        std::path::Path::new(&plugin_path),
        &mut host,
        crate::plugin::v4_support::notification_handler(),
        None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
    )
    .unwrap();
    let dispatch = |host: &mut HostSession<'_>, command: &str| {
        assert!(
            process
                .dispatch(host, command, &mut |_| {})
                .expect("Python dispatch")
        );
    };
    let last = |host: &HostSession<'_>| host.app.command_line.history.last().unwrap().text.clone();
    let viewports = |host: &HostSession<'_>| {
        let mut list: Vec<_> = host
            .document()
            .entities()
            .filter_map(|e| match e {
                EntityType::Viewport(v) => Some((v.common.handle, v.id)),
                _ => None,
            })
            .collect();
        list.sort_by_key(|(h, _)| h.value());
        list
    };
    let create = |width: f64, height: f64, view_height: f64| {
        format!(
            "PY_EVAL ocs.active_document.create_entity('Viewport', owner_handle={}, center=(50, 50, 0), width={width}, height={height}, view_height={view_height}).handle",
            paper.value()
        )
    };
    dispatch(&mut host, &create(80.0, 60.0, 50.0));
    dispatch(&mut host, &create(40.0, 30.0, 10.0));
    dispatch(&mut host, &create(20.0, 20.0, 20.0));
    let list = viewports(&host);
    assert_eq!(list.len(), 3, "{}", last(&host));
    let ids: Vec<i16> = list.iter().map(|(_, id)| *id).collect();
    assert_eq!(
        ids,
        vec![2, 3, 4],
        "scripted viewports get unique ids of at least 2: {ids:?}"
    );
    for (handle, expected) in [
        (list[0].0, 60.0 / 50.0),
        (list[1].0, 30.0 / 10.0),
        (list[2].0, 1.0),
    ] {
        let Some(EntityType::Viewport(v)) = host.document().get_entity(handle) else {
            unreachable!()
        };
        assert!(
            (v.custom_scale - expected).abs() < 1e-12,
            "custom_scale {} vs {expected}",
            v.custom_scale
        );
        assert!(
            !host.app.tabs[0].scene.wire_models_for(&[handle]).is_empty(),
            "viewport {handle:?} draws a frame"
        );
    }
    // The scale follows the geometry; it cannot be set directly.
    let second = list[0].0;
    dispatch(
        &mut host,
        &format!(
            "PY_EVAL ocs.update_many('Zoom', [{{'handle':{}, 'view_height':25.0}}])",
            second.value()
        ),
    );
    let Some(EntityType::Viewport(zoomed)) = host.document().get_entity(second) else {
        unreachable!()
    };
    assert!(
        (zoomed.custom_scale - 60.0 / 25.0).abs() < 1e-12,
        "{}",
        last(&host)
    );
    assert_eq!(zoomed.id, 2, "an edit keeps the id");
    dispatch(
        &mut host,
        &format!(
            "PY_EVAL ocs.update_many('Resize', [{{'handle':{}, 'height':90.0}}])",
            second.value()
        ),
    );
    let Some(EntityType::Viewport(resized)) = host.document().get_entity(second) else {
        unreachable!()
    };
    assert!((resized.custom_scale - 90.0 / 25.0).abs() < 1e-12);
    let before = host.document().get_entity(second).unwrap().clone();
    dispatch(
        &mut host,
        &format!(
            "PY_EVAL ocs.update_many('Scale', [{{'handle':{}, 'custom_scale':3.0}}])",
            second.value()
        ),
    );
    assert!(last(&host).contains("read-only"), "{}", last(&host));
    assert_eq!(host.document().get_entity(second), Some(&before));
    // Control: the engine's default id 0 is not invisible here (there is no
    // sheet viewport to confuse it with), so the derived id matters for
    // uniqueness, not for visibility.
    let mut bare = document::entities::Viewport::new();
    bare.common.owner_handle = paper;
    bare.width = 40.0;
    bare.height = 30.0;
    let bare = host
        .document_mut()
        .add_entity(EntityType::Viewport(Box::new(bare)))
        .unwrap();
    assert_eq!(
        host.document().get_entity(bare).map(|e| match e {
            EntityType::Viewport(v) => v.id,
            _ => -1,
        }),
        Some(0)
    );
    assert!(!host.app.tabs[0].scene.wire_models_for(&[bare]).is_empty());
}

/// Evidence for the RasterImage ledger row: what a save does with a bare
/// image (OCS's native IMAGE command) and with a definition-linked one.
#[test]
#[ignore = "exploratory evidence"]
fn spike_raster_image_definition_persistence() {
    let dir = std::env::temp_dir();
    let path = dir
        .join("ocs_spike_image.png")
        .to_string_lossy()
        .into_owned();
    image::RgbaImage::from_pixel(8, 4, image::Rgba([1, 2, 3, 255]))
        .save(&path)
        .unwrap();
    for linked in [false, true] {
        let mut doc = document::Document::new();
        let mut img = document::entities::RasterImage::with_size(
            &path,
            document::types::Vector3::ZERO,
            8.0,
            4.0,
            16.0,
            8.0,
        );
        if linked {
            let h = doc.allocate_handle();
            let mut def = document::objects::ImageDefinition::with_dimensions(path.clone(), 8, 4);
            def.handle = h;
            def.is_loaded = true;
            doc.objects
                .insert(h, document::objects::ObjectType::ImageDefinition(def));
            img.definition_handle = Some(h);
        }
        let handle = doc.add_entity(EntityType::RasterImage(Box::new(img))).unwrap();
        for (label, document) in [
            (
                "DWG",
                crate::io::load_bytes("i.dwg", document::DwgWriter::write_to_vec(&doc).unwrap())
                    .unwrap(),
            ),
            (
                "DXF",
                crate::io::load_bytes(
                    "i.dxf",
                    document::DxfWriter::new(&doc).write_to_vec().unwrap(),
                )
                .unwrap(),
            ),
        ] {
            let entity = document.get_entity(handle);
            let defs = document
                .objects
                .values()
                .filter(|o| matches!(o, document::objects::ObjectType::ImageDefinition(_)))
                .count();
            let reactors = document
                .objects
                .values()
                .filter(|o| matches!(o, document::objects::ObjectType::ImageDefinitionReactor(_)))
                .count();
            let dicts = document.objects.values().filter(|o| matches!(o, document::objects::ObjectType::Dictionary(d) if d.entries.iter().any(|(k, _)| k.contains("IMAGE")))).count();
            match entity {
                Some(EntityType::RasterImage(i)) => eprintln!(
                    "SPIKE linked={linked} {label}: file_path_ok={} definition={:?} reactor={:?} defs={defs} reactors={reactors} image_dicts={dicts}",
                    i.file_path == path,
                    i.definition_handle.map(|h| h.value()),
                    i.definition_reactor_handle.map(|h| h.value())
                ),
                other => eprintln!(
                    "SPIKE linked={linked} {label}: came back as {:?}",
                    other.map(|e| format!("{e:?}").chars().take(24).collect::<String>())
                ),
            }
        }
    }
}

/// The modify wrappers through Python over the real runner: each drives
/// the real OCS command and the resulting geometry is checked exactly.
#[test]
fn audit_python_modify_wrappers_over_real_ipc() {
    // PEDIT's line-to-polyline conversion runs deep inside a nested command step; a debug
    // build needs more than the 2 MiB a test thread gets (the application's main thread has 8 MiB).
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(modify_wrappers_audit_body)
        .unwrap()
        .join()
        .unwrap();
}

fn modify_wrappers_audit_body() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    // The array assertions below check loose copies; ARRAYRECT/ARRAYPOLAR
    // build associative arrays by default (thread-local, this thread only).
    crate::modules::draw::defaults::set_array_assoc(0.0);
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let process = ocs_plugin_api::process::PluginProcess::spawn(
        std::path::Path::new(&plugin_path),
        &mut host,
        crate::plugin::v4_support::notification_handler(),
        None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
    )
    .unwrap();
    let dir = std::env::temp_dir();
    let run = |host: &mut HostSession<'_>, tag: &str, body: &str| {
        let script = dir.join(format!("ocs_modify_{tag}_{}.py", std::process::id()));
        std::fs::write(&script, format!(concat!(
                "def P(x, y, z=0.0): return {{'x': x, 'y': y, 'z': z}}\n",
                "doc = ocs.active_document\nM = doc.modify\nL = doc.layers\n",
                "refused, failed = [], []\n",
                "def check(tag, fn):\n",
                "    try:\n        fn()\n    except (RuntimeError, TypeError, ValueError):\n        refused.append(tag)\n",
                "    else:\n        failed.append('ACCEPTED_' + tag)\n",
                "def step(tag, fn):\n",
                "    try:\n        return fn()\n    except Exception as error:\n",
                "        failed.append(tag + '_' + ''.join(c if c.isalnum() else '_' for c in str(error))[:45])\n",
                "{body}\n",
                "L.create(('REPORT ' + str(len(refused)) + ' ~ ' + ' '.join(failed))[:250])\n",
            ), body = body)).unwrap();
        assert!(
            process
                .dispatch(host, &format!("PY_RUN {}", script.display()), &mut |_| {})
                .unwrap()
        );
        let _ = std::fs::remove_file(&script);
    };
    let report = |document: &Document| -> (usize, Vec<String>) {
        let name = document
            .layers
            .iter()
            .map(|l| l.name.clone())
            .filter(|n| n.starts_with("REPORT"))
            .last()
            .expect("script report layer");
        let (refused, failed) = name["REPORT".len()..].split_once('~').unwrap();
        (
            refused.trim().parse().unwrap(),
            failed.split_whitespace().map(str::to_owned).collect(),
        )
    };

    run(
        &mut host,
        "build",
        r#"
def line(a, b): return doc.create_entity('Line', start=P(*a), end=P(*b))
def circle(c, r): return doc.create_entity('Circle', center=P(*c), radius=r)
a = line((0, 0), (10, 0))
step('offset', lambda: M.offset(a, 2, (5, 5)))
h = line((100, 0), (110, 0)); v = line((105, -5), (105, 5))
step('trim', lambda: M.trim(h, (108, 0)))
h2 = line((200, 0), (209, 0)); w = line((215, -5), (215, 5))
step('extend', lambda: M.extend(h2, (208, 0)))
f1 = line((300, 0), (310, 0)); f2 = line((300, 0), (300, 10))
step('fillet', lambda: M.fillet(f1, f2, 2, (308, 0), (300, 8)))
m = circle((400, 0), 1)
step('move', lambda: M.move([m], (0, 0, 0), (5, 5, 0)))
c = circle((500, 0), 1)
step('copy', lambda: M.copy([c], (0, 0, 0), (0, 10, 0)))
r = line((600, 0), (610, 0))
step('rotate', lambda: M.rotate([r], (600, 0, 0), 90))
sc = line((700, 0), (710, 0))
step('scale', lambda: M.scale([sc], (700, 0, 0), 2))
mi = line((800, 0), (810, 0))
step('mirror', lambda: M.mirror([mi], (0, 5, 0), (1, 5, 0)))
e = line((900, 0), (910, 0))
step('erase', lambda: M.erase([e]))
ca = line((1300, 0), (1310, 0)); cb = line((1300, 0), (1300, 10))
step('chamfer', lambda: M.chamfer(ca, cb, 2, 3, (1308, 0), (1300, 8)))
ar = line((1400, 0), (1401, 0))
step('array_rect', lambda: M.array_rect([ar], 2, 3, 10, 20))
ap = line((1500, 0), (1501, 0))
step('array_polar', lambda: M.array_polar([ap], (1500, 10, 0), 4, 360))
pl = doc.create_entity('LwPolyline', vertices=[{'location': P(1600, 0)}, {'location': P(1610, 0)}, {'location': P(1610, 10)}])
step('explode', lambda: M.explode([pl]))
j1 = line((1700, 0), (1705, 0)); j2 = line((1705, 0), (1710, 0))
step('join', lambda: M.join([j1, j2]))
bk = line((1800, 0), (1810, 0))
step('break', lambda: M.break_entity(bk, (1802, 0, 0), (1805, 0, 0)))
st = line((1900, 0), (1910, 0))
step('stretch', lambda: M.stretch((1908, -2, 0), (1912, 2, 0), (1910, 0, 0), (1915, 0, 0)))
ln = line((2000, 0), (2010, 0))
step('lengthen', lambda: M.lengthen(ln, 5, (2009, 0, 0)))
def lwp(pts, closed=False): return doc.create_entity('LwPolyline', is_closed=closed, vertices=[{'location': P(*p)} for p in pts])
pc = lwp([(2100, 0), (2110, 0), (2110, 10)])
step('polyline_close', lambda: M.polyline_close(pc))
po = lwp([(2150, 0), (2160, 0), (2160, 10)], True)
step('polyline_open', lambda: M.polyline_open(po))
pw = lwp([(2200, 0), (2210, 0), (2210, 10)])
step('polyline_width', lambda: M.polyline_width(pw, 0.5))
pr = lwp([(2300, 0), (2310, 0), (2310, 10)])
step('polyline_reverse', lambda: M.polyline_reverse(pr))
pj = lwp([(2400, 0), (2410, 0)]); pjl = line((2410, 0), (2420, 0))
step('polyline_join', lambda: M.polyline_join(pj, [pjl]))
pline = line((2500, 0), (2510, 0))
step('polyline_from_line', lambda: M.polyline_width(pline, 1))
pb = line((2600, 0), (2601, 0)); pp = line((2600, 50), (2650, 50))
step('array_path', lambda: M.array_path([pb], pp, 5))
a3 = line((2700, 0), (2701, 0))
step('array_3d', lambda: M.array_3d([a3], 2, 2, 2, 10, 20, 30))
step('run_line', lambda: doc.command('LINE 1100,0 1110,10'))
def interactive():
    with doc.start_command('CIRCLE') as c:
        c.point((1200, 0, 0))
        c.text(3)
        if c.waiting:
            raise RuntimeError('circle still waiting')
step('interactive', interactive)
check('quit', lambda: doc.start_command('QUIT'))
check('newdoc', lambda: doc.command('NEW'))
check('py', lambda: doc.command('PY_RUN nothing'))
check('unknown', lambda: doc.start_command('NOSUCHCOMMAND'))
check('incomplete', lambda: doc.command('OFFSET'))
check('input_without_command', lambda: ocs.command_step('point', {'point': [0, 0, 0]}))
open_command = doc.start_command('LINE')
check('second_command', lambda: doc.start_command('CIRCLE'))
check('run_while_active', lambda: doc.command('POINT 1,1'))
open_command.cancel()
check('bad_point', lambda: ocs.command_step('point', {'point': [0, 0, 0]}))
"#,
    );
    let (refused, failed) = report(host.document());
    assert!(failed.is_empty(), "wrapper failures: {failed:?}");
    assert_eq!(refused, 9);

    let lines: Vec<document::entities::Line> = host
        .document()
        .entities()
        .filter_map(|e| match e {
            EntityType::Line(l) => Some(l.clone()),
            _ => None,
        })
        .collect();
    let circles: Vec<document::entities::Circle> = host
        .document()
        .entities()
        .filter_map(|e| match e {
            EntityType::Circle(c) => Some(c.clone()),
            _ => None,
        })
        .collect();
    let arcs: Vec<document::entities::Arc> = host
        .document()
        .entities()
        .filter_map(|e| match e {
            EntityType::Arc(a) => Some(a.clone()),
            _ => None,
        })
        .collect();
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let has_line = |x1: f64, y1: f64, x2: f64, y2: f64| {
        lines.iter().any(|l| {
            (near(l.start.x, x1) && near(l.start.y, y1) && near(l.end.x, x2) && near(l.end.y, y2))
                || (near(l.start.x, x2)
                    && near(l.start.y, y2)
                    && near(l.end.x, x1)
                    && near(l.end.y, y1))
        })
    };
    let describe = || {
        lines
            .iter()
            .map(|l| format!("({},{})-({},{})", l.start.x, l.start.y, l.end.x, l.end.y))
            .collect::<Vec<_>>()
    };
    assert!(
        has_line(0.0, 0.0, 10.0, 0.0) && has_line(0.0, 2.0, 10.0, 2.0),
        "offset: {:?}",
        describe()
    );
    assert!(has_line(100.0, 0.0, 105.0, 0.0), "trim: {:?}", describe());
    assert!(has_line(200.0, 0.0, 215.0, 0.0), "extend: {:?}", describe());
    assert!(
        arcs.iter()
            .any(|a| near(a.radius, 2.0) && near(a.center.x, 302.0) && near(a.center.y, 2.0)),
        "fillet arc: {arcs:?}"
    );
    assert!(
        circles
            .iter()
            .any(|c| near(c.center.x, 405.0) && near(c.center.y, 5.0)),
        "move: {circles:?}"
    );
    assert!(
        !circles.iter().any(|c| near(c.center.x, 400.0)),
        "move left the original: {circles:?}"
    );
    assert!(
        circles
            .iter()
            .any(|c| near(c.center.x, 500.0) && near(c.center.y, 0.0))
            && circles
                .iter()
                .any(|c| near(c.center.x, 500.0) && near(c.center.y, 10.0)),
        "copy: {circles:?}"
    );
    assert!(
        has_line(600.0, 0.0, 600.0, 10.0),
        "rotate: {:?}",
        describe()
    );
    assert!(has_line(700.0, 0.0, 720.0, 0.0), "scale: {:?}", describe());
    assert!(
        has_line(800.0, 0.0, 810.0, 0.0) && has_line(800.0, 10.0, 810.0, 10.0),
        "mirror keeps the source and adds the reflection: {:?}",
        describe()
    );
    assert!(!has_line(900.0, 0.0, 910.0, 0.0), "erase: {:?}", describe());
    assert!(
        has_line(1100.0, 0.0, 1110.0, 10.0),
        "doc.command run: {:?}",
        describe()
    );
    assert!(
        has_line(1302.0, 0.0, 1300.0, 3.0),
        "chamfer: {:?}",
        describe()
    );
    for (x, y) in [
        (1400.0, 0.0),
        (1420.0, 0.0),
        (1440.0, 0.0),
        (1400.0, 10.0),
        (1420.0, 10.0),
        (1440.0, 10.0),
    ] {
        assert!(
            has_line(x, y, x + 1.0, y),
            "rectangular array member at ({x}, {y}): {:?}",
            describe()
        );
    }
    assert!(
        has_line(1500.0, 0.0, 1501.0, 0.0) && has_line(1500.0, 20.0, 1499.0, 20.0),
        "polar array (start and half turn): {:?}",
        describe()
    );
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.start.x > 1450.0 && l.start.x < 1520.0
                || l.end.x > 1450.0 && l.end.x < 1520.0)
            .count(),
        4,
        "polar array has four members"
    );
    assert!(
        has_line(1600.0, 0.0, 1610.0, 0.0) && has_line(1610.0, 0.0, 1610.0, 10.0),
        "explode: {:?}",
        describe()
    );
    assert!(!host.document().entities().any(|e| matches!(e, EntityType::LwPolyline(p) if p.vertices.first().is_some_and(|v| near(v.location.x, 1600.0)))), "explode removed the polyline");
    assert!(
        has_line(1700.0, 0.0, 1710.0, 0.0) && !has_line(1700.0, 0.0, 1705.0, 0.0),
        "join: {:?}",
        describe()
    );
    assert!(
        has_line(1800.0, 0.0, 1802.0, 0.0)
            && has_line(1805.0, 0.0, 1810.0, 0.0)
            && !has_line(1800.0, 0.0, 1810.0, 0.0),
        "break: {:?}",
        describe()
    );
    assert!(
        has_line(1900.0, 0.0, 1915.0, 0.0),
        "stretch: {:?}",
        describe()
    );
    assert!(
        has_line(2000.0, 0.0, 2015.0, 0.0),
        "lengthen: {:?}",
        describe()
    );
    let polylines: Vec<document::entities::LwPolyline> = host
        .document()
        .entities()
        .filter_map(|e| match e {
            EntityType::LwPolyline(p) => Some(p.clone()),
            _ => None,
        })
        .collect();
    let at = |x: f64| {
        polylines
            .iter()
            .find(|p| p.vertices.iter().any(|v| near(v.location.x, x)))
    };
    let pc = at(2100.0).expect("closed polyline");
    assert!(pc.is_closed, "polyline_close");
    assert!(
        !at(2150.0).expect("opened polyline").is_closed,
        "polyline_open"
    );
    let pw = at(2200.0).expect("widened polyline");
    assert!(
        pw.constant_width == 0.5
            || pw
                .vertices
                .iter()
                .all(|v| v.start_width == 0.5 && v.end_width == 0.5),
        "polyline_width: {pw:?}"
    );
    let pr = at(2300.0).expect("reversed polyline");
    assert_eq!(
        (pr.vertices[0].location.x, pr.vertices[0].location.y),
        (2310.0, 10.0),
        "polyline_reverse: {pr:?}"
    );
    let pj = polylines
        .iter()
        .find(|p| p.vertices.iter().any(|v| near(v.location.x, 2420.0)))
        .expect("joined polyline");
    assert_eq!(pj.vertices.len(), 3, "polyline_join: {pj:?}");
    assert!(
        !has_line(2410.0, 0.0, 2420.0, 0.0),
        "polyline_join consumed the line: {:?}",
        describe()
    );
    let from_line = at(2500.0).expect("a line turned into a polyline");
    assert!(
        from_line.constant_width == 1.0 || from_line.vertices.iter().all(|v| v.start_width == 1.0),
        "polyline_from_line: {from_line:?}"
    );
    assert!(
        !has_line(2500.0, 0.0, 2510.0, 0.0),
        "the line became the polyline: {:?}",
        describe()
    );
    let path_copies: Vec<(f64, f64)> = lines
        .iter()
        .filter(|l| l.start.x > 2599.0 && l.start.x < 2660.0)
        .map(|l| (l.start.x, l.start.y))
        .collect();
    for x in [2600.0, 2612.5, 2625.0, 2637.5, 2650.0] {
        assert!(
            path_copies.iter().any(|p| near(p.0, x) && near(p.1, 0.0)),
            "array_path item at x={x} (five evenly spaced along the 50-long path): {path_copies:?}"
        );
    }
    let three_d: Vec<(f64, f64, f64)> = lines
        .iter()
        .filter(|l| l.start.x > 2699.0 && l.start.x < 2725.0)
        .map(|l| (l.start.x, l.start.y, l.start.z))
        .collect();
    for x in [2700.0, 2720.0] {
        for y in [0.0, 10.0] {
            for z in [0.0, 30.0] {
                assert!(
                    three_d
                        .iter()
                        .any(|p| near(p.0, x) && near(p.1, y) && near(p.2, z)),
                    "array_3d member ({x},{y},{z}): {three_d:?}"
                );
            }
        }
    }
    assert!(
        circles
            .iter()
            .any(|c| near(c.center.x, 1200.0) && near(c.radius, 3.0)),
        "start_command session: {circles:?}"
    );
    assert!(
        host.app.tabs[0].active_cmd.is_none(),
        "no command is left running"
    );

    // U: a wrapper's change is one undoable step (the report layer is the other).
    run(
        &mut host,
        "undo",
        r#"
u = doc.create_entity('Circle', center=P(1000, 0), radius=1)
step('undo_move', lambda: M.move([u], (0, 0, 0), (7, 0, 0)))
"#,
    );
    assert!(report(host.document()).1.is_empty());
    let moved = |document: &Document, x: f64| {
        document.entities().any(
            |e| matches!(e, EntityType::Circle(c) if near(c.center.x, x) && near(c.center.y, 0.0)),
        )
    };
    assert!(moved(host.document(), 1007.0));
    drop(process);
    drop(host);
    app.finish_pending_history(0);
    app.undo_steps(2);
    assert!(
        moved(&app.tabs[0].scene.session.document, 1000.0),
        "undo put the circle back"
    );
    assert!(!moved(&app.tabs[0].scene.session.document, 1007.0));
}

/// A scripted dict is checked all the way down: a nested record (a polyline
/// vertex, a mesh vertex) may not carry an unknown key or omit the field that
/// defines its geometry, so a typo never turns into a silent zero coordinate.
#[test]
fn audit_python_nested_input_is_validated_over_real_ipc() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let process = ocs_plugin_api::process::PluginProcess::spawn(
        std::path::Path::new(&plugin_path),
        &mut host,
        crate::plugin::v4_support::notification_handler(),
        None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
    )
    .unwrap();
    let script = std::env::temp_dir().join(format!("ocs_nested_{}.py", std::process::id()));
    std::fs::write(&script, concat!(
            "def P(x, y, z=0.0): return {'x': x, 'y': y, 'z': z}\n",
            "doc = ocs.active_document\nL = doc.layers\n",
            "refused, problems = [], []\n",
            "def check(tag, fn, expect):\n",
            "    try:\n        fn()\n    except (RuntimeError, TypeError, ValueError) as error:\n",
            "        if expect in str(error):\n            refused.append(tag)\n",
            "        else:\n            problems.append('WRONGMESSAGE_' + tag)\n",
            "    else:\n        problems.append('ACCEPTED_' + tag)\n",
            "def lw(vertices): return lambda: doc.create_entity('LwPolyline', vertices=vertices)\n",
            "ok = {'location': P(0, 0)}\n",
            "check('lw_xy_keys', lw([ok, {'x': 5, 'y': 5}]), 'no property')\n",
            "check('lw_empty_vertex', lw([ok, {}]), 'needs location')\n",
            "check('lw_null_location', lw([ok, {'location': None}]), 'needs location')\n",
            "check('lw_typo', lw([ok, {'location': P(1, 1), 'bulgee': 0.5}]), 'no property')\n",
            "check('lw_message_lists_keys', lw([ok, {'lokation': P(1, 1)}]), 'location')\n",
            "check('poly2d_missing_location', lambda: doc.create_entity('Polyline2D', vertices=[{'flags': 0}, {'location': P(1, 1)}]), 'needs location')\n",
            "check('poly2d_typo', lambda: doc.create_entity('Polyline2D', vertices=[{'location': P(0, 0)}, {'loc': P(1, 1)}]), 'no property')\n",
            "check('mesh_missing_location', lambda: doc.create_entity('PolygonMesh', vertices=[{}]), 'needs location')\n",
            "good = doc.create_entity('LwPolyline', vertices=[ok, {'location': P(10, 0), 'bulge': 0.5}, {'location': P(10, 10)}])\n",
            "good2 = doc.create_entity('Polyline2D', vertices=[{'location': P(0, 0)}, {'location': P(5, 5)}])\n",
            "L.create('REPORT ' + str(len(refused)) + ' ~ ' + ' '.join(problems))\n",
        )).unwrap();
    assert!(
        process
            .dispatch(
                &mut host,
                &format!("PY_RUN {}", script.display()),
                &mut |_| {}
            )
            .unwrap()
    );
    let _ = std::fs::remove_file(&script);
    let name = host
        .document()
        .layers
        .iter()
        .map(|l| l.name.clone())
        .filter(|n| n.starts_with("REPORT"))
        .last()
        .expect("script report layer");
    let (refused, problems) = name["REPORT".len()..].split_once('~').unwrap();
    assert_eq!(problems.trim(), "", "problems: {problems}");
    assert_eq!(refused.trim(), "8");
    // Nothing invalid reached the drawing; the two valid polylines did.
    let document = host.document();
    let lw: Vec<_> = document
        .entities()
        .filter_map(|e| match e {
            EntityType::LwPolyline(p) => Some(p.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(lw.len(), 1, "only the valid LwPolyline was created");
    assert_eq!(lw[0].vertices.len(), 3);
    assert_eq!(lw[0].vertices[1].bulge, 0.5);
    assert_eq!(
        document
            .entities()
            .filter(|e| matches!(e, EntityType::Polyline2D(_)))
            .count(),
        1
    );
    assert!(
        !document
            .entities()
            .any(|e| matches!(e, EntityType::PolygonMesh(_)))
    );
    drop(process);
}

/// The user's SCRIPTCOMMANDS setting gates the command runner, and a script cannot change it.
#[test]
fn script_commands_setting_gates_the_runner() {
    use ocs_plugin_api::host::CommandRequest as R;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    assert!(app.prefs.script_commands, "scripts may run commands by default");
    let run = |app: &mut OpenCADStudio, line: &str| {
        HostSession::new(app, 0).run_command(R::Run { line: line.into() })
    };
    assert!(run(&mut app, "LINE 0,0 10,0").is_ok());

    // A script cannot touch the setting, on or off.
    let refused = run(&mut app, "SCRIPTCOMMANDS 0").unwrap_err();
    assert!(refused.contains("cannot be run from a script"), "{refused}");
    assert!(app.prefs.script_commands);

    // The user turns it off at the command line.
    let reply = app.automation_op(r#"{"op":"run","cmd":"SCRIPTCOMMANDS 0"}"#);
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(!app.prefs.script_commands);
    let refused = run(&mut app, "LINE 0,0 20,0").unwrap_err();
    assert!(refused.contains("turned off"), "{refused}");
    let refused = HostSession::new(&mut app, 0)
        .run_command(R::Start {
            name: "LINE".into(),
        })
        .unwrap_err();
    assert!(refused.contains("turned off"), "{refused}");
    assert_eq!(
        app.tabs[0].scene.session.document.entities().count(),
        1,
        "nothing ran while it was off"
    );
    assert!(
        HostSession::new(&mut app, 0).run_command(R::Cancel).is_ok(),
        "Cancel is still allowed while it is off"
    );

    // And back on.
    app.automation_op(r#"{"op":"run","cmd":"SCRIPTCOMMANDS 1"}"#);
    assert!(app.prefs.script_commands);
    assert!(run(&mut app, "LINE 0,0 20,0").is_ok());
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);
}

/// Exploration harness (not a gate): prints how the real commands answer
/// each step so the wrappers are written against observed prompts.
#[test]
#[ignore]
#[allow(unused_must_use)]
fn spike_command_runner_prompts() {
    use ocs_plugin_api::host::CommandRequest as R;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let show = |label: &str, r: &Result<ocs_plugin_api::host::CommandOutcome, String>| match r {
        Ok(o) => eprintln!(
            "SPIKE {label}: {} prompt={:?} accepts={:?} opts={:?} added={} err={:?}",
            o.status, o.prompt, o.accepts, o.options, o.added, o.error
        ),
        Err(e) => eprintln!("SPIKE {label}: ERR {e}"),
    };
    let run = |host: &mut HostSession<'_>, label: &str, r: R| {
        let out = host.run_command(r);
        show(label, &out);
        out
    };
    let mk = |host: &mut HostSession<'_>, lines: &[&str]| -> Vec<Handle> {
        for l in lines {
            host.run_command(R::Run { line: (*l).into() }).unwrap();
        }
        host.document()
            .entities()
            .map(|e| e.common().handle)
            .collect()
    };
    let hs = mk(&mut host, &["PLINE 2400,0 2410,0", "LINE 2410,0 2420,0"]);
    run(
        &mut host,
        "PEDIT start",
        R::Start {
            name: "PEDIT".into(),
        },
    );
    run(
        &mut host,
        "pick",
        R::Entity {
            handle: hs[0],
            point: [2400.0, 0.0, 0.0],
        },
    );
    run(&mut host, "J", R::Token { text: "J".into() });
    host.app.tabs[0].scene.replace_selection_exact(&[hs[1]]);
    run(&mut host, "selection", R::Selection);
    run(&mut host, "enter", R::Enter);
    run(&mut host, "X", R::Token { text: "X".into() });
    eprintln!(
        "SPIKE final entity count {}",
        host.document().entities().count()
    );
}

#[test]
fn audit_python_raster_image_definition_linkage_over_real_ipc() {
    use document::objects::ObjectType;
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let dir = std::env::temp_dir();
    let (a, b) = (dir.join("ocs_link_a.png"), dir.join("ocs_link_b.png"));
    image::RgbaImage::from_pixel(8, 4, image::Rgba([9, 9, 9, 255]))
        .save(&a)
        .unwrap();
    image::RgbaImage::from_pixel(6, 6, image::Rgba([90, 9, 9, 255]))
        .save(&b)
        .unwrap();
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let process = ocs_plugin_api::process::PluginProcess::spawn(
        std::path::Path::new(&plugin_path),
        &mut host,
        crate::plugin::v4_support::notification_handler(),
        None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
    )
    .unwrap();
    let script = dir.join(format!("ocs_link_{}.py", std::process::id()));
    std::fs::write(
        &script,
        format!(
            concat!(
                "doc = ocs.active_document\n",
                "doc.create_entity('RasterImage', file_path={a:?}, insertion_point=(0, 0, 0))\n",
                "doc.create_entity('RasterImage', file_path={a:?}, insertion_point=(20, 0, 0))\n",
                "doc.create_entity('RasterImage', file_path={b:?}, insertion_point=(40, 0, 0))\n",
            ),
            a = a.display().to_string(),
            b = b.display().to_string()
        ),
    )
    .unwrap();
    assert!(
        process
            .dispatch(
                &mut host,
                &format!("PY_RUN {}", script.display()),
                &mut |_| {}
            )
            .unwrap()
    );
    let _ = std::fs::remove_file(&script);

    // The structure: one definition per file, registered and owned by ACAD_IMAGE_DICT.
    let structure = |document: &Document| {
        let root = document.header.named_objects_dict_handle;
        let Some(ObjectType::Dictionary(root_dict)) = document.objects.get(&root) else {
            panic!("no root dictionary")
        };
        let dict_handle = root_dict.get("ACAD_IMAGE_DICT");
        let entries = dict_handle
            .and_then(|h| match document.objects.get(&h) {
                Some(ObjectType::Dictionary(d)) => Some(d.entries.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let defs: Vec<_> = document
            .objects
            .iter()
            .filter_map(|(h, o)| match o {
                ObjectType::ImageDefinition(d) => Some((*h, d.owner, d.file_name.clone())),
                _ => None,
            })
            .collect();
        let mut images: Vec<_> = document
            .entities()
            .filter_map(|e| match e {
                EntityType::RasterImage(i) => {
                    Some((i.common.handle, i.definition_handle, i.file_path.clone()))
                }
                _ => None,
            })
            .collect();
        images.sort_by_key(|(h, _, _)| h.value());
        (dict_handle, entries, defs, images)
    };
    let check = |label: &str, document: &Document| {
        let (dict, entries, defs, images) = structure(document);
        let dict = dict.unwrap_or_else(|| panic!("{label}: no ACAD_IMAGE_DICT"));
        assert_eq!(defs.len(), 2, "{label}: one definition per file");
        let mut keys: Vec<_> = entries.iter().map(|(k, _)| k.as_str()).collect();
        keys.sort();
        assert_eq!(keys, vec!["ocs_link_a", "ocs_link_b"], "{label}");
        for (key, handle) in &entries {
            let (_, owner, file) = defs
                .iter()
                .find(|(h, _, _)| h == handle)
                .unwrap_or_else(|| panic!("{label}: dangling entry {key}"));
            assert_eq!(*owner, dict, "{label}: {key} is owned by ACAD_IMAGE_DICT");
            assert!(file.contains(key.as_str()), "{label}: {key} -> {file}");
        }
        assert_eq!(images.len(), 3, "{label}");
        assert_eq!(
            images[0].1, images[1].1,
            "{label}: images of one file share a definition"
        );
        assert_ne!(images[0].1, images[2].1, "{label}");
        for (_, definition, path) in &images {
            assert!(
                defs.iter().any(|(h, _, _)| Some(*h) == *definition),
                "{label}: definition resolves"
            );
            assert!(
                path.contains("ocs_link_"),
                "{label}: file path kept: {path}"
            );
        }
    };
    check("live", host.document());
    let dwg = crate::io::load_bytes(
        "link.dwg",
        document::DwgWriter::write_to_vec(host.document()).unwrap(),
    )
    .unwrap();
    let dxf = crate::io::load_bytes(
        "link.dxf",
        document::DxfWriter::new(host.document())
            .write_to_vec()
            .unwrap(),
    )
    .unwrap();
    check("DWG", &dwg);
    check("DXF", &dxf);

    // U: undoing the last image leaves no dangling dictionary entry.
    drop(process);
    drop(host);
    app.finish_pending_history(0);
    app.undo_steps(1);
    let (_, entries, defs, images) = structure(&app.tabs[0].scene.session.document);
    assert!(images.len() < 3);
    for (key, handle) in &entries {
        assert!(
            defs.iter().any(|(h, _, _)| h == handle),
            "undo left a dangling entry {key}"
        );
    }
    for file in [&a, &b] {
        let _ = std::fs::remove_file(file);
    }
}

#[test]
fn staged_python_point_pick_and_cancel_over_real_ipc() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let runner_path = std::env::var_os("OCS_PLUGIN_RUNNER_EXE")
        .expect("set OCS_PLUGIN_RUNNER_EXE to the built OpenCADStudio executable");
    assert!(std::path::Path::new(&runner_path).is_file());
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let process = {
        let mut host = HostSession::new(&mut app, 0);
        std::sync::Arc::new(
            ocs_plugin_api::process::PluginProcess::spawn(
                std::path::Path::new(&plugin_path),
                &mut host,
                crate::plugin::v4_support::notification_handler(),
                None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
            )
            .expect("spawn staged Python plugin"),
        )
    };
    let request = |app: &mut OpenCADStudio, prompt: &str, entity: bool| {
        let mut started = None;
        {
            let mut host = HostSession::new(app, 0);
            let method = if entity {
                "request_entity"
            } else {
                "request_point"
            };
            let cmd = format!("PY_EVAL ocs.active_document.{method}('{prompt}')");
            assert!(
                process
                    .dispatch(&mut host, &cmd, &mut |id| started = Some(id))
                    .unwrap()
            );
        }
        let output = app.command_line.history.last().unwrap().text.clone();
        let token = output
            .split_whitespace()
            .find_map(|part| part.parse::<u64>().ok())
            .unwrap_or_else(|| panic!("Python pick token missing from {output:?}"));
        let id = started.expect("Python request started an interactive command");
        app.set_active_command(
            0,
            Box::new(PluginProcessInteractiveAdapter::new(
                std::sync::Arc::clone(&process),
                id,
            )),
        );
        token
    };

    let picked_token = request(&mut app, "Pick a point", false);
    let result = app.tabs[0]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_point(glam::DVec3::new(3.0, 4.0, 0.0));
    let _ = app.apply_cmd_result(result);
    assert!(app.tabs[0].active_cmd.is_none());
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    &format!("PY_EVAL ocs.active_document.poll_input({picked_token})"),
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains("point")
    );

    let target = {
        let mut host = HostSession::new(&mut app, 0);
        host.add_entity(EntityType::Line(Line::from_points(
            document::types::Vector3::new(6.0, 7.0, 0.0),
            document::types::Vector3::new(9.0, 7.0, 0.0),
        )))
    };
    let entity_token = request(&mut app, "Pick an entity", true);
    assert!(app.tabs[0].active_cmd.as_ref().unwrap().needs_entity_pick());
    let result = app.tabs[0]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_entity_pick(target, glam::DVec3::new(6.0, 7.0, 0.0));
    let _ = app.apply_cmd_result(result);
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    &format!("PY_EVAL ocs.active_document.poll_input({entity_token})"),
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains("entity")
    );
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains(&target.value().to_string())
    );

    let cancelled_token = request(&mut app, "Cancel a point", false);
    let result = app.tabs[0].active_cmd.as_mut().unwrap().on_enter();
    let _ = app.apply_cmd_result(result);
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    &format!("PY_EVAL ocs.active_document.poll_input({cancelled_token})"),
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains("cancelled")
    );
}

/// A script asks for an array drag: the plugin previews the copies while the
/// cursor moves, and the last point runs the script again with the result.
#[test]
fn staged_python_drag_previews_and_resumes_the_script_over_real_ipc() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let runner_path = std::env::var_os("OCS_PLUGIN_RUNNER_EXE")
        .expect("set OCS_PLUGIN_RUNNER_EXE to the built OpenCADStudio executable");
    assert!(std::path::Path::new(&runner_path).is_file());
    let script = std::env::temp_dir().join(format!("ocs_py_drag_{}.py", std::process::id()));
    std::fs::write(
        &script,
        r#"doc = ocs.active_document
result = doc.resume()
if result is None:
    try:
        doc.request_drag(["Base", "Vector"], [], "array")
    except ValueError as error:
        print("refused:", error)
    doc.request_drag(["Base", "Vector", "End"], [[(0, 0), (1, 0), (1, 1)]], "array", "seven")
else:
    print("resumed", result["status"], result["count"], result["state"], result["points"][2])
"#,
    )
    .unwrap();
    let script_path = script.to_string_lossy().replace('\\', "/");
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let process = {
        let mut host = HostSession::new(&mut app, 0);
        std::sync::Arc::new(
            ocs_plugin_api::process::PluginProcess::spawn(
                std::path::Path::new(&plugin_path),
                &mut host,
                crate::plugin::v4_support::notification_handler(),
                None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
            )
            .expect("spawn staged Python plugin"),
        )
    };
    let history = |app: &OpenCADStudio| {
        app.command_line
            .history
            .iter()
            .map(|line| line.text.clone())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut started = None;
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(&mut host, &format!("PY_RUN {script_path}"), &mut |id| {
                    started = Some(id)
                })
                .unwrap()
        );
    }
    let text = history(&app);
    assert!(
        text.contains("refused: request_drag: an array takes 3 prompts"),
        "{text}"
    );
    let id = started.unwrap_or_else(|| panic!("no drag started: {text}"));
    app.set_active_command(
        0,
        Box::new(PluginProcessInteractiveAdapter::new(
            std::sync::Arc::clone(&process),
            id,
        )),
    );
    // A point is a deferred step (`PluginStep`) the app runs with the drawing
    // behind it, as the command driver does.
    let on_point = |app: &mut OpenCADStudio, point: glam::DVec3| {
        let result = app.tabs[0].active_cmd.as_mut().unwrap().on_point(point);
        if matches!(result, crate::command::CmdResult::PluginStep) {
            app.run_plugin_step(0)
        } else {
            result
        }
    };
    let command = app.tabs[0].active_cmd.as_mut().unwrap();
    assert_eq!(command.prompt(), "Base");
    assert!(
        command
            .on_preview_wires(glam::DVec3::new(9.0, 9.0, 0.0))
            .is_empty()
    );
    for point in [
        glam::DVec3::new(10.0, 0.0, 0.0),
        glam::DVec3::new(12.0, 0.0, 0.0),
    ] {
        assert!(matches!(
            on_point(&mut app, point),
            crate::command::CmdResult::NeedPoint
        ));
    }
    let command = app.tabs[0].active_cmd.as_mut().unwrap();
    assert_eq!(command.prompt(), "End");
    // 6.5 units along a 2-unit vector: the rubber line and three copies
    assert_eq!(
        command
            .on_preview_wires(glam::DVec3::new(16.5, 3.0, 0.0))
            .len(),
        4
    );
    let result = on_point(&mut app, glam::DVec3::new(16.5, 3.0, 0.0));
    let crate::command::CmdResult::Script(line) = result else {
        panic!("the last point runs the script again");
    };
    assert!(line.starts_with("PY_RESUME "), "{line}");
    assert!(line.ends_with(&script_path), "{line}");
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(process.dispatch(&mut host, &line, &mut |_| {}).unwrap());
    }
    let text = history(&app);
    assert!(
        text.contains("resumed drag 3 seven [16.5, 3.0, 0.0]"),
        "{text}"
    );
    // the result is read once: the same line again is a first run
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(process.dispatch(&mut host, &line, &mut |_| {}).unwrap());
    }
    let text = history(&app);
    assert_eq!(text.matches("refused: request_drag").count(), 2, "{text}");
    app.tabs[0].active_cmd = None;
    let _ = std::fs::remove_file(&script);
}

/// A script started from a typed line (`PY_RUN <file>`) asks for a point. The
/// file name was the plugin's argument, so it is not an answer to the prompt
/// the script opened, and the line's closing Enter does not cancel it.
#[test]
fn staged_python_typed_line_leaves_the_requested_point_prompt_open() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let runner_path = std::env::var_os("OCS_PLUGIN_RUNNER_EXE")
        .expect("set OCS_PLUGIN_RUNNER_EXE to the built OpenCADStudio executable");
    assert!(std::path::Path::new(&runner_path).is_file());
    let _serial = crate::plugin::external::PROCESS_TESTS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let script = std::env::temp_dir().join(format!("ocs_py_typed_{}.py", std::process::id()));
    std::fs::write(
        &script,
        "ocs.active_document.request_point(\"Pick the corner\")\n",
    )
    .unwrap();
    let script_path = script.to_string_lossy().replace('\\', "/");
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let id = {
        let mut host = HostSession::new(&mut app, 0);
        crate::plugin::external::spawn_into_manager_for_tests(
            std::path::Path::new(&plugin_path),
            &mut host,
            crate::plugin::v4_support::notification_handler(),
        )
        .expect("spawn staged Python plugin")
        .0
    };
    let _ = app.run_command_line(&format!("PY_RUN {script_path}"));
    let prompt = app.tabs[0]
        .active_cmd
        .as_ref()
        .map(|command| command.prompt());
    if let Some(command) = app.tabs[0].active_cmd.as_mut() {
        let _ = command.on_enter();
    }
    app.tabs[0].active_cmd = None;
    crate::plugin::external::remove_plugin_for_tests(&id);
    let _ = std::fs::remove_file(&script);
    assert_eq!(
        prompt.as_deref(),
        Some("Pick the corner"),
        "history: {:?}",
        app.command_line
            .history
            .iter()
            .map(|line| line.text.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn staged_python_tabs_isolate_tokens_and_notifications() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let runner_path = std::env::var_os("OCS_PLUGIN_RUNNER_EXE")
        .expect("set OCS_PLUGIN_RUNNER_EXE to the built OpenCADStudio executable");
    assert!(std::path::Path::new(&runner_path).is_file());
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(2));
    app.tabs[1].is_start = false;
    let tab0 = app.tabs[0].id;
    let tab1 = app.tabs[1].id;
    assert_ne!(tab0, tab1);
    let process = {
        let mut host = HostSession::new(&mut app, 0);
        std::sync::Arc::new(
            ocs_plugin_api::process::PluginProcess::spawn(
                std::path::Path::new(&plugin_path),
                &mut host,
                crate::plugin::v4_support::notification_handler(),
                None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
            )
            .expect("spawn staged Python plugin"),
        )
    };
    let mut started = None;
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    "PY_EVAL ocs.active_document.request_point('Tab zero')",
                    &mut |id| started = Some(id)
                )
                .unwrap()
        );
    }
    let token = app
        .command_line
        .history
        .last()
        .unwrap()
        .text
        .split_whitespace()
        .find_map(|part| part.parse::<u64>().ok())
        .expect("pick token");
    app.set_active_command(
        0,
        Box::new(PluginProcessInteractiveAdapter::new(
            std::sync::Arc::clone(&process),
            started.unwrap(),
        )),
    );
    {
        let mut host = HostSession::new(&mut app, 1);
        assert!(
            process
                .dispatch(
                    &mut host,
                    &format!("PY_EVAL ocs.active_document.poll_input({token})"),
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains("None"),
        "other tab must not consume the pending token"
    );
    let result = app.tabs[0]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_point(glam::DVec3::new(2.0, 3.0, 0.0));
    let _ = app.apply_cmd_result(result);
    {
        let mut host = HostSession::new(&mut app, 1);
        assert!(
            process
                .dispatch(
                    &mut host,
                    &format!("PY_EVAL ocs.active_document.poll_input({token})"),
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains("None")
    );
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    &format!("PY_EVAL ocs.active_document.poll_input({token})"),
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains("point")
    );

    use ocs_plugin_api::host::HostNotification;
    process
        .notify_plugin(
            None,
            HostNotification::DrawingChanged {
                tab_id: tab0,
                epoch: 101,
            },
        )
        .unwrap();
    process
        .notify_plugin(
            None,
            HostNotification::DrawingChanged {
                tab_id: tab1,
                epoch: 202,
            },
        )
        .unwrap();
    // Notifications are best-effort and consumed by the runner's reader
    // thread before its next Dispatch. Give that thread a bounded handoff.
    std::thread::sleep(std::time::Duration::from_millis(50));
    let poll_events_until = |app: &mut OpenCADStudio, tab: usize, epoch: &str| {
        let mut output = String::new();
        for _ in 0..10 {
            {
                let mut host = HostSession::new(app, tab);
                assert!(
                    process
                        .dispatch(
                            &mut host,
                            "PY_EVAL ocs.active_document.poll_events()",
                            &mut |_| {}
                        )
                        .unwrap()
                );
            }
            output = app.command_line.history.last().unwrap().text.clone();
            if output.contains(epoch) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        output
    };
    let other_events = poll_events_until(&mut app, 1, "202");
    assert!(
        other_events.contains("202") && !other_events.contains("101"),
        "{other_events}"
    );
    let first_events = poll_events_until(&mut app, 0, "101");
    assert!(
        first_events.contains("101") && !first_events.contains("202"),
        "{first_events}"
    );

    for epoch in 0..257 {
        process
            .notify_plugin(
                None,
                HostNotification::DrawingChanged {
                    tab_id: tab0,
                    epoch,
                },
            )
            .unwrap();
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    "PY_EVAL ocs.active_document.poll_events()",
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    let overflow = &app.command_line.history.last().unwrap().text;
    assert!(
        overflow.contains("overflow") && overflow.contains("dropped"),
        "{overflow}"
    );

    process
        .notify_plugin(
            None,
            HostNotification::DrawingChanged {
                tab_id: tab0,
                epoch: 303,
            },
        )
        .unwrap();
    process
        .notify_plugin(None, HostNotification::DocumentTabClosed { tab_id: tab0 })
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    "PY_EVAL ocs.active_document.poll_events()",
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line.history.last().unwrap().text.contains("[]"),
        "closing a tab must discard its queued events"
    );
}
