//! IMPORTPOINTS run on point files as field software and spreadsheets
//! write them.

use super::*;

/// One imported point: number, name, easting, northing, level, description.
type Row = (u32, Option<String>, f64, f64, Option<f64>, Option<String>);

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

fn rows(app: &OpenCADStudio) -> Vec<Row> {
    c3d::cogo_points(&app.tabs[app.active_tab].scene.session.document)
        .into_iter()
        .map(|p| {
            let level = (p.position.z != c3d::NO_ELEVATION).then_some(p.position.z);
            (p.number, p.name, p.position.x, p.position.y, level, p.description)
        })
        .collect()
}

/// The points and the lines written to the command line by an import of
/// `bytes` into `app`.
fn import(app: &mut OpenCADStudio, format: &str, bytes: &[u8]) -> (Vec<Row>, String) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static FILE: AtomicU32 = AtomicU32::new(0);
    let path = std::env::temp_dir().join(format!("ocs importpoints {} {}.csv", std::process::id(), FILE.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&path, bytes).unwrap();
    let before = app.command_line.history.len();
    let i = app.active_tab;
    app.import_points(i, format, &path.to_string_lossy());
    let _ = std::fs::remove_file(&path);
    let said = app.command_line.history.iter().skip(before).map(|l| l.text.clone()).collect::<Vec<_>>().join("\n");
    (rows(app), said)
}

fn s(text: &str) -> Option<String> {
    Some(text.to_string())
}

#[test]
fn names_with_letters_are_kept() {
    let (points, said) = import(&mut new_app(), "PNEZD", b"CG01,6000000.000,500000.000,10.500,EP\n7,6000001,500001,10.6,EP\nCG02,6000002,500002,10.7,\n");
    assert_eq!(
        points,
        vec![
            (7, None, 500001.0, 6000001.0, Some(10.6), s("EP")),
            (8, s("CG01"), 500000.0, 6000000.0, Some(10.5), s("EP")),
            (9, s("CG02"), 500002.0, 6000002.0, Some(10.7), None),
        ]
    );
    assert!(said.contains("3 point(s) created, 0 line(s) skipped"), "{said}");
}

#[test]
fn point_file_lines_in_each_column_order() {
    let (points, _) = import(&mut new_app(), "PNEZD", b"1,200.5,100.25,10,TREE OAK\n\n2 300 400 5 MH 12\n");
    assert_eq!(points[0], (1, None, 100.25, 200.5, Some(10.0), s("TREE OAK")));
    assert_eq!(points[1].5, s("MH 12"));
    let (points, _) = import(&mut new_app(), "ENZ", b"100\t200\t3");
    assert_eq!(points, vec![(1, None, 100.0, 200.0, Some(3.0), None)]);
    let (points, _) = import(&mut new_app(), "PENZD", b"7,10,20,1");
    assert_eq!(points, vec![(7, None, 10.0, 20.0, Some(1.0), None)]);
}

#[test]
fn a_byte_order_mark_does_not_cost_the_first_point() {
    let text = "1,6000000,500000,10.5,EP\n2,6000001,500001,10.6,EP\n";
    let utf8 = [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat();
    let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    for bytes in [utf8, utf16] {
        let (points, said) = import(&mut new_app(), "PNEZD", &bytes);
        assert_eq!(points.iter().map(|p| (p.0, p.1.clone())).collect::<Vec<_>>(), vec![(1, None), (2, None)], "{said}");
    }
}

#[test]
fn quotes_semicolons_and_tabs() {
    let want = vec![(1, None, 500000.25, 6000000.5, Some(10.5), s("EP, left"))];
    for text in [
        "\"1\",\"6000000.5\",\"500000.25\",\"10.5\",\"EP, left\"\r\n",
        "1;6000000.5;500000.25;10.5;EP, left\r\n",
        "1;6000000,5;500000,25;10,5;\"EP, left\"\r\n",
        "1\t6000000.5\t500000.25\t10.5\tEP, left\r\n",
        "1 6000000.5 500000.25 10.5 EP, left\r\n",
    ] {
        assert_eq!(import(&mut new_app(), "PNEZD", text.as_bytes()).0, want, "{text}");
    }
    let (points, _) = import(&mut new_app(), "PNEZD", b"\"CG 01\",600,500,10,\"2\"\" PIPE\"\nCG 02\t601\t501\t11\tEP\n3,602,502,12,EP,,\n4,603,503,13,3\" PIPE\n");
    assert_eq!(points[2], (5, s("CG 01"), 500.0, 600.0, Some(10.0), s("2\" PIPE")));
    assert_eq!(points[3], (6, s("CG 02"), 501.0, 601.0, Some(11.0), s("EP")));
    assert_eq!(points[0].5, s("EP"), "a spreadsheet's empty columns at the end");
    assert_eq!(points[1].5, s("3\" PIPE"));
}

#[test]
fn a_point_without_a_level_has_none() {
    let (points, said) = import(&mut new_app(), "PNEZD", b"1,600,500,,EP\n2\t601\t501\t\tEP\n3,602,502,0,EP\n");
    assert_eq!(points.iter().map(|p| p.4).collect::<Vec<_>>(), vec![None, None, Some(0.0)], "{said}");
    assert!(points.iter().all(|p| p.5 == s("EP")));
    let (points, _) = import(&mut new_app(), "PNE", b"1,600,500\n");
    assert_eq!(points[0].4, None, "a format without a level column");
}

#[test]
fn tabs_that_line_up_columns_do_not_lose_the_level() {
    let (points, _) = import(&mut new_app(), "PNEZD", b"1\t600\t500\t\t4\tEP\n");
    assert_eq!(points, vec![(1, None, 500.0, 600.0, Some(4.0), s("EP"))]);
}

#[test]
fn a_description_is_never_read_as_coordinates() {
    let (points, said) = import(&mut new_app(), "PNEZD", b"1,,500,10,TREE 5 6 7 8\n");
    assert!(points.is_empty() && said.contains("Line 1 skipped"), "{said}");
}

#[test]
fn a_skipped_line_is_named_with_its_reason() {
    let (points, said) = import(&mut new_app(), "PNEZD", b"P,N,E,Z,D\n1,600,500,10,EP\n\n2,600,5OO,10,EP\n3,600\n4,\"6,000\",500,10,EP\n");
    assert_eq!(points.len(), 1);
    assert!(said.contains("1 point(s) created, 4 line(s) skipped"), "{said}");
    for line in ["Line 1 skipped: \"N\" is not a number.", "Line 4 skipped: \"5OO\" is not a number.", "Line 5 skipped: not enough columns.", "Line 6 skipped: \"6,000\" is not a number."] {
        assert!(said.contains(line), "{line} in {said}");
    }
    let (_, said) = import(&mut new_app(), "PNEZD", "x\n".repeat(25).as_bytes());
    assert!(said.contains("Line 10 skipped") && !said.contains("Line 11 skipped") && said.contains("15 more"), "{said}");
}

#[test]
fn a_number_or_name_used_already_is_reported() {
    let mut app = new_app();
    import(&mut app, "PNEZD", b"1,600,500,10,EP\nCG01,601,501,10,EP\n");
    let (points, said) = import(&mut app, "PNEZD", b"1,602,502,11,EP\ncg01,603,503,12,EP\nCG02,604,504,13,EP\nCG02,605,505,14,EP\n");
    assert_eq!(points.len(), 6, "every shot is imported");
    assert_eq!(points.iter().map(|p| p.1.clone()).collect::<Vec<_>>(), vec![None, s("CG01"), None, None, s("CG02"), None]);
    assert!(said.contains("Line 1: number 1 is used already, the point is 3."), "{said}");
    assert!(said.contains("Line 2: name \"cg01\" is used already, the point is 4 without a name."), "{said}");
    assert!(said.contains("Line 4: name \"CG02\" is used already, the point is 6 without a name."), "{said}");
}

#[test]
fn a_named_point_does_not_take_the_number_of_a_later_one() {
    let (points, said) = import(&mut new_app(), "PNEZD", b"CG01,600,500,10,EP\n1,601,501,10,EP\n2,602,502,10,EP\n");
    assert_eq!(points.iter().map(|p| (p.0, p.1.clone(), p.2)).collect::<Vec<_>>(), vec![(1, None, 501.0), (2, None, 502.0), (3, s("CG01"), 500.0)]);
    assert!(!said.contains("used already"), "{said}");
}

#[test]
fn a_number_too_large_becomes_a_name() {
    let (points, _) = import(&mut new_app(), "PNEZD", b"4000000000,600,500,10,EP\n0,601,501,10,EP\n,602,502,10,EP\n");
    assert_eq!(points.iter().map(|p| (p.0, p.1.clone())).collect::<Vec<_>>(), vec![(1, s("4000000000")), (2, s("0")), (3, None)]);
}

#[test]
fn one_undo_takes_the_import_back() {
    let mut app = new_app();
    import(&mut app, "PNEZD", b"CG01,600,500,10,EP\nCG02,601,501,10,EP\n");
    app.undo_active_tab();
    assert!(rows(&app).is_empty());
}

/// Times a file of named points (run by hand: `--ignored --nocapture`).
#[test]
#[ignore]
fn time_named_points() {
    for count in [500, 2000, 5000] {
        let text: String = (0..count).map(|k| format!("CG{k:05},{},{},10.5,EP\n", 6_000_000 + k, 500_000 + k)).collect();
        let started = std::time::Instant::now();
        let (points, _) = import(&mut new_app(), "PNEZD", text.as_bytes());
        println!("{count} named points: {:.2} s, {} imported", started.elapsed().as_secs_f64(), points.len());
    }
}
