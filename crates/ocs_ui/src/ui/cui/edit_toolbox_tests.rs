use super::*;
use crate::ui::cui::merge::Cui;
use crate::ui::cui::{Tool, Toolbar, ToolbarItem};

fn command(id: &str, group: &str) -> CommandDef {
    CommandDef {
        id: id.into(),
        name: id.into(),
        macro_: format!("^C^C_{id}"),
        group: group.into(),
        ..CommandDef::default()
    }
}

fn toolbox(name: &str, order: &[&str]) -> Toolbox {
    Toolbox {
        name: name.into(),
        order: order.iter().map(|s| s.to_string()).collect(),
        ..Toolbox::default()
    }
}

/// The main file: Draw (line, circle, used on a toolbar), Edit (move), an
/// empty Old; a partial file ET: Draw (x).
fn setup() -> Cui {
    let main = CuiFile {
        commands: vec![
            command("line", "Draw"),
            command("circle", "Draw"),
            command("move", "Edit"),
        ],
        toolboxes: vec![
            toolbox("Draw", &["line", "circle"]),
            toolbox("Edit", &["move"]),
            toolbox("Old", &[]),
        ],
        toolbars: vec![Toolbar {
            alias: "TB_Draw".into(),
            title: "Draw".into(),
            items: vec![ToolbarItem::Tool(Tool {
                cmd: "line".into(),
                ..Tool::default()
            })],
            ..Toolbar::default()
        }],
        ..CuiFile::default()
    };
    let theirs = CuiFile {
        group: "ET".into(),
        commands: vec![command("x", "Draw")],
        toolboxes: vec![toolbox("Draw", &["x"])],
        ..CuiFile::default()
    };
    Cui::new(main, vec![theirs], CuiFile::default())
}

/// Run `edit` on the user's and the partial files, then put them back.
fn run<T>(
    cui: &mut Cui,
    edit: impl FnOnce(Files<'_>, &CuiFile, &CuiFile, &[CommandDef]) -> T,
) -> T {
    let mut user = cui.user().clone();
    let mut partials = cui.partials().to_vec();
    let below = cui.below_user().clone();
    let resolved = cui.resolved().clone();
    let base = cui.base_commands().to_vec();
    let out = edit(
        Files {
            user: &mut user,
            partials: &mut partials,
        },
        &below,
        &resolved,
        &base,
    );
    for partial in partials {
        cui.load_partial(partial);
    }
    cui.set_user(user);
    out
}

fn ids(cui: &Cui, name: &str) -> Vec<String> {
    cui.resolved()
        .toolbox_tools(name)
        .iter()
        .map(|c| c.id.clone())
        .collect()
}

#[test]
fn a_toolbox_is_renamed_with_its_tools() {
    let mut cui = setup();
    let new = run(&mut cui, |f, b, r, _| {
        rename_toolbox(f, b, r, "Draw", "Shapes")
    });
    assert_eq!(new.as_deref(), Ok("Shapes"));
    assert_eq!(ids(&cui, "Shapes"), ["line", "circle"]);
    assert!(cui.resolved().toolbox("Draw").is_none());
    // Renamed again: still the one of the main file.
    run(&mut cui, |f, b, r, _| {
        rename_toolbox(f, b, r, "Shapes", "Forms")
    })
    .unwrap();
    assert_eq!(ids(&cui, "Forms"), ["line", "circle"]);
    let taken = run(&mut cui, |f, b, r, _| {
        rename_toolbox(f, b, r, "Forms", "edit")
    });
    assert_eq!(taken, Err(EditError::NameTaken));
    let theirs = run(&mut cui, |f, b, r, _| {
        rename_toolbox(f, b, r, "ET:Draw", "Lines")
    });
    assert_eq!(theirs.as_deref(), Ok("ET:Lines"));
    assert_eq!(ids(&cui, "ET:Lines"), ["ET:x"]);
}

#[test]
fn only_an_empty_toolbox_is_deleted() {
    let mut cui = setup();
    let full = run(&mut cui, |f, b, r, _| delete_toolbox(f, b, r, "Draw"));
    assert_eq!(full, Err(EditError::NotEmpty));
    run(&mut cui, |f, b, r, _| delete_toolbox(f, b, r, "Old")).unwrap();
    assert!(cui.resolved().toolbox("Old").is_none());
    run(&mut cui, |f, _, r, _| append_toolbox(f, r, None, "Mine")).unwrap();
    run(&mut cui, |f, b, r, _| delete_toolbox(f, b, r, "Mine")).unwrap();
    assert!(cui.resolved().toolbox("Mine").is_none());
    // The user's file keeps the removal of the main file's.
    assert!(cui.user().toolbox("Old").is_some_and(|t| t.deleted));
    assert!(cui.user().toolbox("Mine").is_none());
}

#[test]
fn a_tool_is_added_at_its_place() {
    let mut cui = setup();
    let tool = NewTool {
        title: "Hello".into(),
        command: "^C^C_LINE".into(),
        ..NewTool::default()
    };
    let id = run(&mut cui, |f, _, r, _| {
        add_tool(f, r, "Draw", Some(1), &tool)
    })
    .unwrap();
    assert_eq!(id, "hello");
    assert_eq!(ids(&cui, "Draw"), ["line", "hello", "circle"]);
    let theirs = run(&mut cui, |f, _, r, _| {
        add_tool(f, r, "ET:Draw", None, &tool)
    })
    .unwrap();
    assert_eq!(theirs, "ET:hello");
    assert_eq!(ids(&cui, "ET:Draw"), ["ET:x", "ET:hello"]);
    let untitled = NewTool::default();
    let refused = run(&mut cui, |f, _, r, _| {
        add_tool(f, r, "Draw", None, &untitled)
    });
    assert_eq!(refused, Err(EditError::BadTitle));
    // Was `a_toolbox_is_added_to_its_file`.
    {
        let mut cui = setup();
        let mine = run(&mut cui, |f, _, r, _| append_toolbox(f, r, None, "Mine"));
        assert_eq!(mine.as_deref(), Ok("Mine"));
        let theirs = run(&mut cui, |f, _, r, _| {
            append_toolbox(f, r, Some("ET"), "More")
        });
        assert_eq!(theirs.as_deref(), Ok("ET:More"));
        assert!(cui.partials()[0].toolbox("More").is_some());
        let taken = run(&mut cui, |f, _, r, _| append_toolbox(f, r, None, "draw"));
        assert_eq!(taken, Err(EditError::NameTaken));
        let empty = run(&mut cui, |f, _, r, _| append_toolbox(f, r, None, "  "));
        assert_eq!(empty, Err(EditError::BadTitle));
        assert_eq!(
            cui.resolved().toolbox_names(),
            ["Draw", "Edit", "Old", "Mine", "ET:Draw", "ET:More"]
        );
    }
}

#[test]
fn a_tool_moves_and_changes_place() {
    let mut cui = setup();
    // Up within its toolbox.
    run(&mut cui, |f, _, r, base| {
        move_tool(f, base, r, "circle", "Draw", Some(0))
    })
    .unwrap();
    assert_eq!(ids(&cui, "Draw"), ["circle", "line"]);
    // Into another toolbox of the same file: one copy.
    run(&mut cui, |f, _, r, base| {
        move_tool(f, base, r, "circle", "Edit", Some(0))
    })
    .unwrap();
    assert_eq!(ids(&cui, "Edit"), ["circle", "move"]);
    assert_eq!(ids(&cui, "Draw"), ["line"]);
    // Within the partial file.
    let tool = NewTool {
        title: "Y".into(),
        ..NewTool::default()
    };
    run(&mut cui, |f, _, r, _| {
        add_tool(f, r, "ET:Draw", None, &tool)
    })
    .unwrap();
    run(&mut cui, |f, _, r, base| {
        move_tool(f, base, r, "ET:y", "ET:Draw", Some(0))
    })
    .unwrap();
    assert_eq!(ids(&cui, "ET:Draw"), ["ET:y", "ET:x"]);
}

#[test]
fn a_tool_moved_into_another_file_is_copied() {
    let mut cui = setup();
    // A shipped command stays where it was too.
    let landed = run(&mut cui, |f, _, r, base| {
        move_tool(f, base, r, "move", "ET:Draw", None)
    })
    .unwrap();
    assert_eq!(landed, "ET:move");
    assert_eq!(ids(&cui, "ET:Draw"), ["ET:x", "ET:move"]);
    assert_eq!(ids(&cui, "Edit"), ["move"]);
    // A partial file's unused one leaves it.
    let landed = run(&mut cui, |f, _, r, base| {
        move_tool(f, base, r, "ET:x", "Edit", None)
    })
    .unwrap();
    assert_eq!(landed, "x");
    assert_eq!(ids(&cui, "Edit"), ["move", "x"]);
    assert_eq!(ids(&cui, "ET:Draw"), ["ET:move"]);
}

#[test]
fn only_an_unused_tool_of_its_own_is_deleted() {
    let mut cui = setup();
    let used = run(&mut cui, |f, _, r, base| delete_tool(f, base, r, "line"));
    assert_eq!(used, Err(EditError::InUse(vec!["Draw".into()])));
    let shipped = run(&mut cui, |f, _, r, base| delete_tool(f, base, r, "circle"));
    assert_eq!(shipped, Err(EditError::Shipped));
    let tool = NewTool {
        title: "Hello".into(),
        ..NewTool::default()
    };
    run(&mut cui, |f, _, r, _| add_tool(f, r, "Draw", None, &tool)).unwrap();
    run(&mut cui, |f, _, r, base| delete_tool(f, base, r, "hello")).unwrap();
    assert_eq!(ids(&cui, "Draw"), ["line", "circle"]);
    run(&mut cui, |f, _, r, base| delete_tool(f, base, r, "ET:x")).unwrap();
    assert!(ids(&cui, "ET:Draw").is_empty());
}

/// A renamed shipped toolbox is a change in "Manage your
/// customizations"; reverting it brings back the shipped name.
#[test]
fn a_renamed_toolbox_is_a_change_that_goes_back() {
    use crate::ui::cui::changes::{changes, revert, Kind, Part};
    let mut cui = setup();
    run(&mut cui, |f, b, r, _| {
        rename_toolbox(f, b, r, "Draw", "Shapes")
    })
    .unwrap();
    let change = changes(&cui)
        .into_iter()
        .find(|c| c.part == Part::Toolbox("Shapes".into()))
        .expect("listed");
    assert_eq!(change.kind, Kind::Modified);
    let mut user = cui.user().clone();
    let below = cui.below_user().clone();
    revert(&mut user, &below, &change.part);
    cui.set_user(user);
    assert!(cui.resolved().toolbox("Draw").is_some());
    assert!(cui.resolved().toolbox("Shapes").is_none());
}

/// A copy of a command sits after it, in the same toolbox and file, with an
/// id of its own.
#[test]
fn a_duplicated_tool_follows_the_one_it_is_of() {
    let mut cui = setup();
    for (id, toolbox) in [("line", "Draw"), ("ET:x", "ET:Draw")] {
        let copy = run(&mut cui, |files, _, resolved, _| {
            crate::ui::cui::duplicate::command(files, resolved, id)
        })
        .expect("copied");
        let tools = ids(&cui, toolbox);
        let at = tools.iter().position(|t| t == id).expect("still there");
        assert_eq!(tools.get(at + 1), Some(&copy), "{tools:?}");
        let (from, copy) = (
            cui.resolved().command(id).unwrap(),
            cui.resolved().command(&copy).unwrap(),
        );
        assert_eq!(from.macro_, copy.macro_);
        assert_ne!(from.name, copy.name);
    }
    assert_eq!(cui.user().commands.len(), 1, "the other is in the partial");
}
