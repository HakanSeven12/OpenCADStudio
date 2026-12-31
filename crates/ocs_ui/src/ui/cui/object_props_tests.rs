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
    for kind in kinds_in("Face").expect("the faces") {
        let mut face = ObjectProps::new(kind);
        face.set(Which::Rollover, "Area", Some(""));
        file.object_props.push(face);
    }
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
    assert!(text.contains("if=\"closed\""));
    let back = xml::read(&text).expect("reads back");
    assert_eq!(sorted(&back), sorted(&lists));
    let line = back.object_props("LWPOLYLINE").expect("a polyline");
    assert!(line.shows(Which::Rollover, "area", true));
    assert!(!line.shows(Which::Rollover, "area", false));
    // A kind that is a group since then stands for every kind in it.
    let older = file(
        "<PropertiesRoot><PropertyGroup Name=\"Entity\"><Entity Name=\"Dimension\"><Rollover>\
         <Property ID=\"DimStyle\"/></Rollover></Entity></PropertyGroup></PropertiesRoot>",
    );
    for kind in kinds_in("Dimension").expect("the dimensions") {
        let props = older.object_props(kind).expect(kind);
        assert!(props.rollover.contains_key("DimStyle"), "{kind}");
    }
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

    // The open and the closed ones of a kind: the file has only a condition
    // for the closed ones.
    let tick = |user: &CuiFile, kind: &str| {
        resolved(user).props_tick(Which::Rollover, kind, "Area", |_| true)
    };
    let set = |user: &mut CuiFile, kind: &str, on: bool| {
        let now = resolved(user);
        super::set(user, &now, &below, Which::Rollover, kind, "Area", on);
    };
    let (open, closed) = ("LWPOLYLINE:open", "LWPOLYLINE:closed");
    let ticks = |user: &CuiFile| [open, closed, "LWPOLYLINE"].map(|kind| tick(user, kind));
    assert_eq!(ticks(&user), [Tick::Off, Tick::On, Tick::Some]);
    set(&mut user, open, true);
    assert_eq!(ticks(&user), [Tick::On, Tick::On, Tick::On]);
    // It is a change to list, and to take back there.
    let cui = Cui::new(below.clone(), Vec::new(), user.clone());
    let mut listed = Vec::new();
    changes(&cui, &mut listed);
    assert_eq!(listed.len(), 1);
    revert_change(&mut user, &below, "LWPOLYLINE");
    assert!(user.object_props.is_empty());
    set(&mut user, closed, false);
    assert_eq!(ticks(&user), [Tick::Off, Tick::Off, Tick::Off]);
    set(&mut user, closed, true);
    assert!(user.object_props.is_empty());

    // A group is each kind in it; one left out of Quick Properties stays so.
    let now = resolved(&user);
    leave_out(&mut user, &now, &below, "TEXT", true);
    let now = resolved(&user);
    super::set(
        &mut user,
        &now,
        &below,
        Which::Quick,
        "@Text",
        "Layer",
        true,
    );
    let now = resolved(&user);
    let quick = |kind: &str| now.object_props(kind).and_then(|p| p.quick.clone());
    assert_eq!(quick("TEXT"), None);
    assert!(quick("MTEXT").is_some_and(|list| list.contains_key("Layer")));
    assert!(quick("LINE").is_some_and(|list| !list.contains_key("Layer")));
}

/// A user who changed one kind, or all of them, gets the lists a later
/// version ships for a new kind, and for the kinds they left alone.
#[test]
fn a_later_version_reaches_the_kinds_the_user_left_alone() {
    let later = {
        let mut file = shipped();
        for (kind, id) in [("SPLINE", "Degree"), ("ELLIPSE", "Area")] {
            let props = file.object_props.iter_mut().find(|p| p.kind == kind);
            props.expect(kind).set(Which::Rollover, id, Some(""));
        }
        file
    };
    // This version has no splines yet.
    let mut below = shipped();
    below.object_props.retain(|p| p.kind != "SPLINE");
    for (kind, left_alone) in [("LINE", &["SPLINE", "ELLIPSE"][..]), (ALL, &["SPLINE"])] {
        let mut user = CuiFile::default();
        set(
            &mut user,
            &below,
            &below,
            Which::Rollover,
            kind,
            "Color",
            false,
        );
        let user = xml::read(&xml::write(&user)).expect("reads back");
        assert_eq!(user.object_props.len() == 1, kind != ALL);
        let mut now = later.clone();
        lay_over(&mut now, user.object_props);
        for kind in left_alone {
            assert_eq!(now.object_props(kind), later.object_props(kind), "{kind}");
        }
        assert!(now.object_props("LINE").is_some_and(|p| !p.shows(
            Which::Rollover,
            "color",
            false
        )));
    }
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

/// An export with one changed kind brings the change over, also when it
/// takes everything away, and leaves the other kinds of the receiver.
#[test]
fn an_export_of_one_kind_brings_its_change() {
    use crate::ui::cui::main_cui;
    use crate::ui::cui::share::{pack, Shared};
    let below = main_cui();
    let mut sender = CuiFile::default();
    leave_out(&mut sender, below, below, "TEXT", true);
    let text = pack(&sender, &Shared::default(), "backup");
    let mut user = CuiFile::default();
    set(
        &mut user,
        below,
        below,
        Which::Rollover,
        "CIRCLE",
        "Color",
        false,
    );
    let mut resolved = below.clone();
    lay_over(&mut resolved, user.object_props.clone());
    Incoming::new(xml::read(&text).expect("reads")).apply(
        &mut user,
        &resolved,
        &[Item::Part(Part::ObjectProps(ALL.to_string()))].into(),
        crate::ui::cui::import::Clash::Replace,
    );
    assert_eq!(user.object_props("TEXT"), sender.object_props("TEXT"));
    assert!(user.object_props("TEXT").is_some_and(|p| p.quick.is_none()));
    assert!(user.object_props("CIRCLE").is_some());
}

/// A group in the group of all that this version does not know comes back out
/// of a save, with what is in it.
#[test]
fn an_unknown_group_inside_is_kept() {
    let group = "<PropertyGroup Name=\"Hologram\"><Rollover><Property ID=\"Depth\"/></Rollover></PropertyGroup>";
    let read = file(&format!(
        "<PropertiesRoot><PropertyGroup Name=\"Entity\">{group}\
         <Rollover><Property ID=\"Color\"/></Rollover></PropertyGroup></PropertiesRoot>"
    ));
    assert!(!read.object_props.is_empty());
    let again = xml::write(&read);
    assert!(again.contains(group), "{again}");
    assert_eq!(xml::read(&again).expect("reads back").extra, read.extra);
}
