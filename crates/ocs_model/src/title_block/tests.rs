use super::block::{self, Logo, Shape};
use super::edit::{Direction, MOST_CELLS};
use super::layout::{layout, LayoutError, Rect};
use super::store::{from_pieces, to_pieces, StoreError, MOST_CHARS};
use super::*;
use crate::catalog::paper_catalog::catalog;
use document::{Document, EntityType};

fn design(paper: &str, orientation: Orientation, style: Style) -> Design {
    let paper = catalog().iter().find(|own| own.label == paper).unwrap();
    Design::start("test".into(), Sheet::new(paper, orientation), style)
}

fn a3(style: Style) -> Design {
    design("ISO A3", Orientation::Landscape, style)
}

fn cell_of(design: &Design, tag: &str) -> u32 {
    let found = design
        .cells()
        .into_iter()
        .find(|cell| matches!(&cell.content, Content::Field(field) if field.tag == tag));
    found.unwrap().id
}

fn field<'a>(design: &'a mut Design, tag: &str) -> &'a mut Field {
    let id = cell_of(design, tag);
    match &mut design.cell_mut(id).unwrap().content {
        Content::Field(field) => field,
        _ => unreachable!(),
    }
}

/// The cells cover the area and do not lie over one another.
fn check_cells(design: &Design) {
    let mut bare = design.clone();
    for cell in design.cells() {
        bare.cell_mut(cell.id).unwrap().content = Content::Empty;
    }
    let own = layout(&bare).unwrap();
    let sum: f64 = own.cells.iter().map(|(_, r)| r.w * r.h).sum();
    assert!((sum / (own.area.w * own.area.h) - 1.0).abs() < 1e-9);
    for (n, (_, a)) in own.cells.iter().enumerate() {
        for (_, b) in &own.cells[n + 1..] {
            let w = a.right().min(b.right()) - a.x.max(b.x);
            let h = a.top().min(b.top()) - a.y.max(b.y);
            assert!(w < 1e-6 || h < 1e-6, "{a:?} {b:?}");
        }
    }
}

#[test]
fn every_start_design_fits_its_paper() {
    let papers = catalog().iter().filter(|paper| {
        let small = ["ISO A4", "ANSI A", "ARCH A"];
        paper.variant == crate::catalog::paper_catalog::PaperVariant::Standard
            && (small.contains(&&*paper.label) || paper.portrait_mm().0 >= 275.0)
    });
    let mut count = 0;
    for paper in papers {
        for orientation in [Orientation::Portrait, Orientation::Landscape] {
            for style in Style::ALL {
                let own = Design::start("x".into(), Sheet::new(paper, orientation), style);
                let name = format!("{} {orientation:?} {style:?}", paper.label);
                let parts = layout(&own).unwrap_or_else(|e| panic!("{name}: {e:?}"));
                check_cells(&own);
                assert_eq!(own.cells().len(), 10, "{name}");
                assert_eq!(parts.values.len(), 10 + 12 - 1, "{name}");
                assert!(parts.logo.is_some());
                let border = parts.border;
                for label in parts
                    .texts
                    .iter()
                    .chain(parts.values.iter().map(|v| &v.label))
                {
                    assert!(border.contains(label.at), "{name}: {label:?}");
                    assert!(border.contains((label.at.0, label.at.1 + label.height)));
                    assert!(!parts.free.contains((label.at.0, label.at.1 + label.height)));
                }
                for end in parts.lines.iter().flatten() {
                    assert!(border.contains(*end), "{name}: {end:?}");
                }
                assert!(
                    parts.free.w * parts.free.h > 0.4 * border.w * border.h,
                    "{name}"
                );
                count += 1;
            }
        }
    }
    assert!(count >= 15 * 2 * 3, "{count}");
}

#[test]
fn a_line_between_cells_is_drawn_once() {
    for style in Style::ALL {
        let lines = layout(&a3(style)).unwrap().lines;
        for (n, a) in lines.iter().enumerate() {
            for b in &lines[n + 1..] {
                let upright = |l: &[(f64, f64); 2]| (l[0].0 - l[1].0).abs() < 1e-9;
                if upright(a) != upright(b) {
                    continue;
                }
                let turn = |p: (f64, f64)| if upright(a) { (p.1, p.0) } else { p };
                let ([a0, a1], [b0, b1]) = (a.map(turn), b.map(turn));
                let common =
                    a0.0.max(a1.0).min(b0.0.max(b1.0)) - a0.0.min(a1.0).max(b0.0.min(b1.0));
                assert!((a0.1 - b0.1).abs() > 1e-9 || common < 1e-6, "{a:?} {b:?}");
            }
        }
    }
}

#[test]
fn what_cannot_be_drawn_is_refused_with_its_cell() {
    let mut wide = a3(Style::BottomStrip);
    wide.sheet.left = 500.0;
    assert_eq!(layout(&wide), Err(LayoutError::NoRoom));

    let mut nan = a3(Style::BottomStrip);
    nan.sheet.top = f64::NAN;
    assert_eq!(layout(&nan), Err(LayoutError::NoRoom));

    let mut high = a3(Style::BottomStrip);
    let title = cell_of(&high, "TITLE");
    field(&mut high, "TITLE").height = 40.0;
    let error = layout(&high).unwrap_err();
    assert_eq!(error, LayoutError::CellTooSmall(title));
    assert_eq!(error.cell(&high), Some(title));

    // The second line of the title has this name.
    let mut twice = a3(Style::BottomStrip);
    let date = cell_of(&twice, "DATE");
    field(&mut twice, "DATE").tag = "title_2".into();
    let error = layout(&twice).unwrap_err();
    assert!(matches!(&error, LayoutError::SameTag(tag) if tag.eq_ignore_ascii_case("TITLE_2")));
    assert!(error.cell(&twice).is_some());
    assert_ne!(date, 0);

    let mut blank = a3(Style::BottomStrip);
    field(&mut blank, "DATE").tag = "THE DATE".into();
    assert_eq!(layout(&blank), Err(LayoutError::EmptyTag(date)));
}

#[test]
fn a_move_changes_two_places_and_back() {
    let start = a3(Style::BottomStrip);
    let mut own = start.clone();
    let title = cell_of(&own, "TITLE");
    let place = |d: &Design, id| {
        layout(d)
            .unwrap()
            .cells
            .iter()
            .find(|c| c.0 == id)
            .unwrap()
            .1
    };
    let before = place(&own, title);
    // The two cells to the left share the edge half each: the first wins or
    // the other, but it comes back.
    assert!(own.move_cell(title, Direction::Right));
    assert!(place(&own, title).x > before.x);
    assert!(own.move_cell(title, Direction::Left));
    check_cells(&own);

    let sheet = cell_of(&start, "SHEET");
    let mut edge = start.clone();
    assert!(!edge.move_cell(sheet, Direction::Right));
    assert_eq!(edge, start);

    let mut swapped = start.clone();
    assert!(swapped.swap(title, sheet));
    assert_eq!(place(&swapped, sheet), before);
    assert!(swapped.swap(sheet, title));
    assert_eq!(swapped, start);
    assert!(!swapped.swap(title, title));
}

#[test]
fn many_edits_keep_the_area_full() {
    for style in Style::ALL {
        let mut own = a3(style);
        let mut state = 7_u32;
        for step in 0..300 {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let cells: Vec<u32> = own.cells().iter().map(|cell| cell.id).collect();
            let id = cells[(state >> 16) as usize % cells.len()];
            match step % 7 {
                0 => _ = own.split_cell(id, Axis::Row),
                1 => _ = own.split_cell(id, Axis::Column),
                2 => _ = own.add_cell(id),
                3 => _ = own.move_cell(id, Direction::Up),
                4 => _ = own.set_weight(id, 1.7),
                5 => _ = own.move_cell(id, Direction::Left),
                _ => _ = own.remove_cell(id),
            }
            check_cells(&own);
            let mut ids: Vec<u32> = own.cells().iter().map(|cell| cell.id).collect();
            assert!(ids.len() <= MOST_CELLS && ids.iter().all(|id| *id < own.next));
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), own.cells().len());
        }
        while own.cells().len() > 1 {
            let id = own.cells()[0].id;
            assert!(own.remove_cell(id));
        }
        let last = own.cells()[0].id;
        assert!(!own.remove_cell(last));
        assert!(own.add_cell(last).is_some());
        check_cells(&own);
        assert!(!own.set_weight(last, f64::NAN) && !own.set_weight(last, 0.0));
    }
}

#[test]
fn a_new_name_is_free() {
    let own = a3(Style::BottomStrip);
    assert_eq!(own.free_tag("NOTE", 0), "NOTE");
    assert_eq!(own.free_tag("date", 0), "date_2");
    assert_eq!(own.free_tag("DATE", cell_of(&own, "DATE")), "DATE");
    assert_eq!(own.free_tag("TITLE", 0), "TITLE_3");
}

#[test]
fn a_design_comes_back_from_its_pieces() {
    for style in Style::ALL {
        let mut own = a3(style);
        field(&mut own, "CLIENT").label = "Büro Łódź 図面 \"x\"".repeat(9);
        let pieces = to_pieces(&own).unwrap();
        assert!(pieces.iter().all(|piece| piece.len() <= 250));
        assert_eq!(from_pieces(&pieces).unwrap(), own);
        assert_eq!(from_pieces(&pieces[1..]), Err(StoreError::Damaged));
        own.version = VERSION + 1;
        let newer = to_pieces(&own).unwrap();
        assert_eq!(from_pieces(&newer), Err(StoreError::NewerVersion));
    }
    assert_eq!(from_pieces::<&str>(&[]), Err(StoreError::Damaged));
}

#[test]
fn the_most_cells_fit_in_the_record_and_too_much_is_refused() {
    let mut own = a3(Style::BottomStrip);
    let like = own.cell(cell_of(&own, "CHECKED")).unwrap().content.clone();
    while let Some(id) = own.add_cell(cell_of(&own, "SHEET")) {
        own.cell_mut(id).unwrap().content = like.clone();
    }
    assert_eq!(own.cells().len(), MOST_CELLS);
    let size: usize = to_pieces(&own).unwrap().iter().map(String::len).sum();
    assert!(size < MOST_CHARS * 3 / 4, "{size}");
    field(&mut own, "CLIENT").label = "x".repeat(MOST_CHARS);
    assert_eq!(to_pieces(&own), Err(StoreError::TooLong));
}

fn logo() -> Logo {
    let square = vec![(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (0.0, 20.0)];
    let shape = Shape {
        outlines: vec![square],
        fill: Some([200, 10, 10]),
        stroke: Some(([0, 0, 0], 1.0, true)),
    };
    Logo::from_shapes(&[shape], (40.0, 20.0))
}

#[test]
fn a_logo_keeps_its_proportions_in_its_cell() {
    let room = Rect {
        x: 10.0,
        y: 20.0,
        w: 30.0,
        h: 30.0,
    };
    let wide = block::fit((40.0, 20.0), room);
    assert_eq!(
        wide,
        Rect {
            x: 10.0,
            y: 27.5,
            w: 30.0,
            h: 15.0
        }
    );
    let high = block::fit((10.0, 20.0), room);
    assert_eq!(
        high,
        Rect {
            x: 17.5,
            y: 20.0,
            w: 15.0,
            h: 30.0
        }
    );
}

#[test]
fn the_design_and_the_logo_come_back_from_the_objects() {
    let document = Document::new();
    let own = a3(Style::BottomStrip);
    let parts = layout(&own).unwrap();
    let made = block::entities(&document, &own, &parts, Some(&logo())).unwrap();
    assert!(made
        .iter()
        .all(|entity| entity.common().layer == block::LAYER));
    assert_eq!(block::design_of(&made).unwrap().unwrap(), own);
    let back = block::logo_of(&made).unwrap();
    assert_eq!(back.entities.len(), 2);
    assert!((back.size.0 / back.size.1 - 2.0).abs() < 1e-9);
    // Made again from what was read, it is in the same place.
    let again = block::entities(&document, &own, &parts, Some(&back)).unwrap();
    let line = |all: &[EntityType]| {
        all.iter()
            .filter_map(|e| match e {
                EntityType::LwPolyline(line) => Some(line.clone()),
                _ => None,
            })
            .nth(1)
            .unwrap()
    };
    let (a, b) = (line(&made), line(&again));
    assert!((a.constant_width - b.constant_width).abs() < 1e-9 && a.constant_width > 0.0);
    for (a, b) in a.vertices.iter().zip(&b.vertices) {
        assert!((a.location.x - b.location.x).abs() < 1e-9);
        assert!((a.location.y - b.location.y).abs() < 1e-9);
    }
    assert!(block::logo_of(&block::entities(&document, &own, &parts, None).unwrap()).is_none());
}

#[test]
fn an_edit_by_hand_is_seen() {
    let own = a3(Style::RightStrip);
    let parts = layout(&own).unwrap();
    let mut document = Document::new();
    let made = block::entities(&document, &own, &parts, Some(&logo())).unwrap();
    crate::entities::doc_edit::define_block_raw_doc(
        &mut document,
        "FRAME",
        document::types::Vector3::ZERO,
        &made,
    );
    block::finish(&mut document, "FRAME", &own, &parts);
    assert!(!block::edited_by_hand(&document, "FRAME", &own));
    assert_eq!(block::designs(&document).len(), 1);
    let line = document
        .entities_in_block("FRAME")
        .find(|entity| matches!(entity, EntityType::Line(_)))
        .unwrap()
        .common()
        .handle;
    if let Some(EntityType::Line(line)) = document.get_entity_mut(line) {
        line.end.x += 3.0;
    }
    assert!(block::edited_by_hand(&document, "FRAME", &own));
}

#[test]
fn a_property_with_a_value_keeps_it() {
    let own = a3(Style::BottomStrip);
    let parts = layout(&own).unwrap();
    let mut document = Document::new();
    let list = &mut document.summary_info.custom_properties;
    list.push(("client".into(), "Acme".into()));
    let made = block::entities(&document, &own, &parts, None).unwrap();
    crate::entities::doc_edit::define_block_raw_doc(
        &mut document,
        "FRAME",
        document::types::Vector3::ZERO,
        &made,
    );
    block::finish(&mut document, "FRAME", &own, &parts);
    assert_eq!(block::property(&document, "Client"), "Acme");
    assert_eq!(document.summary_info.custom_properties.len(), 2);
    let shown = document
        .entities_in_block("FRAME")
        .find_map(|entity| match entity {
            EntityType::AttributeDefinition(own) if own.tag == "CLIENT" => {
                Some(own.default_value.clone())
            }
            _ => None,
        });
    assert_eq!(shown.as_deref(), Some("Acme"));
}

#[test]
fn a_restart_and_a_replaced_cell_are_other_cells() {
    let sheet = Sheet::new(&catalog()[0], Orientation::Landscape);
    let mut design = Design::start("a".into(), sheet, Style::BottomStrip);
    let old: Vec<u32> = design.cells().iter().map(|cell| cell.id).collect();
    let new = design.replace(old[1], Content::Empty).unwrap();
    assert!(!old.contains(&new) && design.cell(old[1]).is_none());
    design.restart(Style::CornerBlock);
    assert!(design
        .cells()
        .iter()
        .all(|cell| cell.id > new && cell.id < design.next));
    layout(&design).unwrap();
}

#[test]
fn a_sheet_in_other_units_keeps_the_cells_on_the_paper() {
    let paper = |units| catalog().iter().find(|paper| paper.units == units).unwrap();
    let mm = Sheet::new(paper(PaperUnits::Millimeters), Orientation::Landscape);
    let inch = Sheet::new(paper(PaperUnits::Inches), Orientation::Landscape);
    let mut design = Design::start("a".into(), mm.clone(), Style::BottomStrip);
    let before = design.clone();
    design.set_sheet(inch);
    assert!((design.area.1 * 25.4 - before.area.1).abs() < 1e-9);
    design.set_sheet(mm);
    assert!((design.area.1 - before.area.1).abs() < 1e-9);
    let height = |design: &Design| {
        design.cells().iter().find_map(|cell| match &cell.content {
            Content::Field(field) => Some(field.height),
            _ => None,
        })
    };
    assert!((height(&design).unwrap() - height(&before).unwrap()).abs() < 1e-9);
}

#[test]
fn a_damaged_design_is_refused() {
    let sheet = Sheet::new(
        &crate::catalog::paper_catalog::catalog()[0],
        crate::catalog::paper_catalog::Orientation::Landscape,
    );
    let good = Design::start("a".into(), sheet, Style::BottomStrip);
    let back = |design: &Design| store::from_pieces(&store::to_pieces(design).unwrap());
    assert_eq!(back(&good), Ok(good.clone()));
    let leaf = |id| {
        Node::Leaf(Cell {
            id,
            content: Content::Empty,
        })
    };
    let split = |parts| Node::Split(Axis::Row, parts);
    let nodes = [
        split(vec![]),
        split(vec![(1.0, split(vec![]))]),
        split(vec![(0.0, leaf(1)), (0.0, leaf(2))]),
        split(vec![(-1.0, leaf(1)), (1.0, leaf(2))]),
        split(vec![(1.0, leaf(1)), (1.0, leaf(1))]),
        split((1..200).map(|id| (1.0, leaf(id))).collect()),
        // The next cell would get an id that is taken.
        leaf(good.next),
        Node::Leaf(Cell {
            id: 1,
            content: Content::Text {
                text: "a".into(),
                height: 0.0,
                align: Align::Left,
            },
        }),
    ];
    for root in nodes {
        let bad = Design {
            root,
            ..good.clone()
        };
        assert_eq!(
            back(&bad),
            Err(store::StoreError::Damaged),
            "{:?}",
            bad.root
        );
    }
    let mut bad = good;
    bad.sheet.width = -1.0;
    assert_eq!(back(&bad), Err(store::StoreError::Damaged));
}
