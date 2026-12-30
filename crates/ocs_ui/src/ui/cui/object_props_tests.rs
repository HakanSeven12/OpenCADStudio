use super::*;
use crate::ui::cui::changes::Part;
use crate::ui::cui::import::{Incoming, Item};
use crate::ui::cui::xml;

/// `lists` in a file of their own.
fn file(lists: &str) -> CuiFile {
    let text = format!(
        "<CustSection><MenuGroup Name=\"T\"><MenuRoot>{lists}</MenuRoot></MenuGroup></CustSection>"
    );
    xml::read(&text).expect("reads")
}

/// Every kind shows a colour, all but a circle a layer, a closed polyline
/// its area, and the circle something OCS has no name for.
fn shipped() -> CuiFile {
    let mut file = CuiFile::default();
    for kind in kinds() {
        let mut props = ObjectProps::new(kind);
        props.set(Which::Rollover, "Color", Some(""));
        props.set(Which::Quick, "Color", Some(""));
        if kind != "CIRCLE" {
            props.set(Which::Rollover, "Layer", Some(""));
        }
        file.object_props.push(props);
    }
    let polyline = file
        .object_props
        .iter_mut()
        .find(|p| p.kind == "LWPOLYLINE");
    polyline
        .expect("a polyline")
        .set(Which::Rollover, "Area", Some(CLOSED));
    let circle = file.object_props.iter_mut().find(|p| p.kind == "CIRCLE");
    circle
        .expect("a circle")
        .set(Which::Rollover, "Shininess", Some(""));
    let mut face = ObjectProps::new("FACE");
    face.set(Which::Rollover, "Area", Some(""));
    file.object_props.push(face);
    file
}

fn sorted(file: &CuiFile) -> Vec<ObjectProps> {
    let mut lists = file.object_props.clone();
    lists.sort_by(|a, b| a.kind.cmp(&b.kind));
    lists
}

#[test]
fn the_lists_read_back_as_written() {
    let lists = shipped();
    let text = xml::write(&lists);
    // Said once for all, and a layer at each kind but the one without.
    assert_eq!(text.matches("ID=\"Color\"").count(), 2);
    assert!(text.contains("if=\"closed\""));
    let back = xml::read(&text).expect("reads back");
    assert_eq!(sorted(&back), sorted(&lists));
    let line = back.object_props("LWPOLYLINE").expect("a polyline");
    assert!(line.shows(Which::Rollover, "area", true));
    assert!(!line.shows(Which::Rollover, "area", false));
}

#[test]
fn ticks_and_revert_keep_what_the_user_chose() {
    let below = shipped();
    let mut user = CuiFile::default();
    let resolved = |user: &CuiFile| {
        let mut out = below.clone();
        lay_over(&mut out, user.object_props.clone());
        out
    };
    let tick = |user: &CuiFile, kind: &str| {
        resolved(user).props_tick(Which::Rollover, kind, "Layer", |_| true)
    };
    let mut set = |user: &mut CuiFile, kind: &str, on: bool| {
        let now = resolved(user);
        super::set(user, &now, &below, Which::Rollover, kind, "Layer", on);
    };
    assert_eq!(tick(&user, ALL), Tick::Some);
    set(&mut user, ALL, true);
    assert_eq!(tick(&user, ALL), Tick::On);
    set(&mut user, "LINE", false);
    assert_eq!(
        (tick(&user, "LINE"), tick(&user, ALL)),
        (Tick::Off, Tick::Some)
    );
    // The file keeps it, the closed condition too.
    user = xml::read(&xml::write(&user)).expect("reads back");
    assert_eq!(
        (tick(&user, "LINE"), tick(&user, "CIRCLE")),
        (Tick::Off, Tick::On)
    );
    let now = resolved(&user);
    revert(&mut user, &now, &below, "LINE");
    assert_eq!(
        (tick(&user, "LINE"), tick(&user, "CIRCLE")),
        (Tick::On, Tick::On)
    );
    let now = resolved(&user);
    revert(&mut user, &now, &below, ALL);
    assert!(user.object_props.is_empty());
}

/// The other form: classes by name, rows as the palette names them.
#[test]
fn the_lists_of_other_files_are_read_by_class() {
    let row =
        |name: &str| format!("<QuickObjectProperty><Name>{name}</Name></QuickObjectProperty>");
    let kind = |class: &str, rows: &str| {
        format!(
            "<QuickObjectType><Name>x</Name><QuickClassName>{class}</QuickClassName>\
             <QuickProperties><QuickObjectPropertyCategory><Name>General</Name><QuickProperties>\
             {rows}</QuickProperties></QuickObjectPropertyCategory></QuickProperties></QuickObjectType>"
        )
    };
    let quick = kind(
        "AcDbCircle",
        &(row("Layer") + &row("Center X") + &row("Center Y")),
    ) + &kind("AcDbLine", &row("Layer"))
        + &kind("AcDbUnheardOf", &row("Layer"));
    let tip = kind("AcDbCircle", &(row("Radius") + &row("Shininess")));
    let mut read = file(&format!(
        "<QuickPropertiesRoot>{quick}</QuickPropertiesRoot>\
         <RolloverTooltipRoot>{tip}</RolloverTooltipRoot>"
    ));
    // A class OCS does not know goes back where it was.
    let there = "<QuickPropertiesRoot><QuickObjectType>";
    assert!(read.extra.len() == 1 && read.extra[0].starts_with(there));
    let circle = read.object_props("CIRCLE").expect("a circle").clone();
    for field in ["layer", "center_x"] {
        assert!(circle.shows(Which::Quick, field, false), "{field}");
    }
    assert_eq!(circle.quick.map(|list| list.len()), Some(2));
    assert!(circle.rollover.contains_key("Radius"));
    assert_eq!(unknown(&read.object_props), 1);
    // The file has no tooltip for a line: that stays as it is.
    let below = shipped();
    let mut user = CuiFile::default();
    Incoming::new(read.clone()).apply(
        &mut user,
        &below,
        &[Item::Part(Part::ObjectProps(ALL.to_string()))].into(),
        crate::ui::cui::import::Clash::Replace,
    );
    let (now, was) = (user.object_props("LINE"), below.object_props("LINE"));
    let (now, was) = (now.expect("a line"), was.expect("a line"));
    assert_eq!(now.rollover, was.rollover);
    assert!(now.shows(Which::Quick, "layer", false) && !now.shows(Which::Quick, "color", false));
    read.extra.clear();
    read.object_props.retain(|p| p.kind == "CIRCLE");
    assert_eq!(
        xml::read(&xml::write(&read))
            .expect("reads back")
            .object_props,
        read.object_props
    );
}
