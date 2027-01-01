use super::xml::{read, write};
use super::*;

/// A place referring to command `cmd`, with its own `label`.
fn place(cmd: &str, label: &str) -> Tool {
    Tool {
        cmd: cmd.into(),
        label: label.into(),
        title: label.into(),
        ..Tool::default()
    }
}

fn command_def(id: &str, name: &str, macro_: &str, group: &str) -> command::CommandDef {
    command::CommandDef {
        id: id.into(),
        name: name.into(),
        macro_: macro_.into(),
        small: Some(Image::Builtin(format!("draw/{}", name.to_lowercase()))),
        group: group.into(),
        ..command::CommandDef::default()
    }
}

/// `file` without the ids places get when read, to compare what it holds.
fn without_ids(mut file: CuiFile) -> CuiFile {
    command::for_each_tool(&mut file, &mut |tool| tool.id.clear());
    let flyouts = |items: &mut Vec<ToolbarItem>| {
        for item in items {
            if let ToolbarItem::Flyout(flyout) = item {
                flyout.id.clear();
            }
        }
    };
    for toolbar in &mut file.toolbars {
        flyouts(&mut toolbar.items);
    }
    if let Some(qat) = &mut file.qat {
        flyouts(&mut qat.items);
    }
    fn splits(rows: &mut [ribbon::PanelRow]) {
        for row in rows {
            for item in &mut row.items {
                match item {
                    ribbon::PanelItem::Split(split) => split.id.clear(),
                    ribbon::PanelItem::SubPanel(sub) => splits(sub),
                    _ => {}
                }
            }
        }
    }
    for panel in &mut file.ribbon_panels {
        splits(&mut panel.rows);
    }
    file
}

/// A file with every item kind.
fn sample() -> CuiFile {
    CuiFile {
        group: "OCS".into(),
        // In the order the file keeps them: by group.
        commands: vec![
            command_def("line", "Line", "LINE", "Draw"),
            command_def("circle", "Center", "CIRCLE", "Draw"),
            command_def("pline", "Pline", "PLINE", "Draw"),
            command::CommandDef {
                id: "mine".into(),
                name: "Mine".into(),
                macro_: "^C^C_LINE 0,0\n1,1\t".into(),
                help: "Does \"things\" <fast> & well".into(),
                small: Some(Image::File("/home/me/my icon.svg".into())),
                large: Some(Image::File("C:\\icons\\big.png".into())),
                group: String::new(),
                cli: String::new(),
            },
            command_def("new", "New", "NEW", "File"),
            command_def("pdf", "PDF", "EXPORTPDF", "File"),
            command_def("qsave", "Save", "QSAVE", "File"),
        ],
        toolboxes: [
            ("Draw", &["line", "circle", "pline"][..]),
            ("", &["mine"][..]),
            ("File", &["new", "pdf", "qsave"][..]),
        ]
        .into_iter()
        .map(|(name, ids)| crate::ui::cui::Toolbox {
            name: name.into(),
            order: ids.iter().map(|id| id.to_string()).collect(),
            ..Default::default()
        })
        .collect(),
        shortcut_menus: vec![Menu {
            alias: "CMEDIT".into(),
            title: "Edit".into(),
            items: vec![MenuItem::Item(place("line", "&Line"))],
            ..Menu::default()
        }],
        toolbars: vec![
            Toolbar {
                alias: "TB_Draw".into(),
                uid: String::new(),
                title: "Draw".into(),
                pos: ToolbarPos::Left,
                display: true,
                rows: 2,
                x: 12.5,
                y: 40.0,
                items: vec![
                    ToolbarItem::Tool(place("line", "")),
                    ToolbarItem::Flyout(Flyout {
                        id: "draw.circle".into(),
                        title: "Circle".into(),
                        target: "draw-circle".into(),
                        own_icon: None,
                    }),
                    ToolbarItem::Separator,
                    ToolbarItem::Control(ControlKind::Layer, None),
                    ToolbarItem::Tool(place("mine", "My own")),
                ],
                extra: Vec::new(),
                deleted: false,
            },
            Toolbar {
                alias: "draw-circle".into(),
                title: "Circle".into(),
                items: vec![
                    ToolbarItem::Tool(place("circle", "")),
                    ToolbarItem::Flyout(Flyout {
                        id: "circle.more".into(),
                        title: "More".into(),
                        target: "TB_Draw".into(),
                        own_icon: Some(Image::Builtin("draw/circle".into())),
                    }),
                ],
                ..Toolbar::default()
            },
        ],
        menus: vec![Menu {
            alias: "file".into(),
            title: "&File".into(),
            generated: String::new(),
            items: vec![
                MenuItem::Item(place("new", "&New")),
                MenuItem::Separator,
                MenuItem::Sub(Menu {
                    alias: "file-export".into(),
                    title: "E&xport".into(),
                    items: vec![MenuItem::Item(place("pdf", ""))],
                    ..Menu::default()
                }),
                MenuItem::Sub(Menu {
                    alias: "file-toolbars".into(),
                    title: "Toolbars".into(),
                    generated: "toolbars".into(),
                    ..Menu::default()
                }),
            ],
            extra: Vec::new(),
            deleted: false,
            aliases: Vec::new(),
        }],
        qat: Some(QatDef {
            items: vec![
                ToolbarItem::Tool(place("qsave", "")),
                ToolbarItem::Control(ControlKind::UndoList, None),
                ToolbarItem::Separator,
            ],
        }),
        workspaces: vec![Workspace {
            name: "classic".into(),
            id: "wsclassic".into(),
            description: "Bars only".into(),
            default: true,
            menubar: Tristate::On,
            ribbon: Tristate::Off,
            menus: Some(vec![WsRef::new("edit"), WsRef::new("file")]),
            toolbars: vec![
                WorkspaceToolbar {
                    alias: "TB_Draw".into(),
                    pos: ToolbarPos::Left,
                    row: 1,
                    offset: 120.0,
                    ..WorkspaceToolbar::default()
                },
                WorkspaceToolbar {
                    alias: "TB_Zoom".into(),
                    pos: ToolbarPos::Floating,
                    x: 300.0,
                    y: 200.5,
                    cols: 3,
                    ..WorkspaceToolbar::default()
                },
            ],
            qat: WsQat::At(QatPosition::BelowRibbon),
            button_size: ButtonSize::Large,
            ribbon_tabs: Some(vec![WsRef::new("MyTools"), WsRef::new("mine")]),
            panels: vec![WsPanel {
                id: "LAYERS".into(),
                title: "Layers".into(),
                display: Tristate::On,
                state: Some(PanelState::Floating),
                float_x: Some(300.0),
                float_y: Some(160.0),
                float_width: Some(200.0),
                float_height: Some(600.0),
                ..WsPanel::default()
            }],
            stacks: vec![WsStack {
                id: "RDOCK".into(),
                active: "PROPERTIES".into(),
                collapse: "auto".into(),
            }],
            on_switch: vec!["qsave".into()],
            attrs: vec![("ScrollBars".into(), "ignore".into())],
            ..Workspace::default()
        }],
        workspace_list: Some(vec![
            WsListEntry::workspace("classic"),
            WsListEntry::separator(),
        ]),
        // Written and read back: what the switch list knew of.
        workspace_known: vec!["ribbon".into(), "classic".into()],
        shipped_tabs: Vec::new(),
        shipped_lists: Vec::new(),
        ribbon_panels: vec![ribbon_sample()],
        tab_rules: vec![ribbon::TabRule {
            rule: ribbon::ContextRule::BlockEdit,
            tabs: vec!["MyTools".into()],
        }],
        ribbon_tabs: vec![ribbon::RibbonTabDef {
            alias: "mine".into(),
            title: "Mine".into(),
            keytip: "M".into(),
            panels: vec!["my-draw".into()],
            ..ribbon::RibbonTabDef::default()
        }],
        double_clicks: Vec::new(),
        mouse_buttons: Vec::new(),
        object_props: Vec::new(),
        lisp_files: Vec::new(),
        // A key with a letter, a named key, and one taken away.
        accelerators: vec![
            Accelerator {
                key: "Ctrl+N".into(),
                command: "new".into(),
            },
            Accelerator {
                key: "Ctrl+F2".into(),
                command: "line".into(),
            },
            Accelerator {
                key: String::new(),
                command: "circle".into(),
            },
        ],
        extra: vec![r#"<MenuAccelerator platform="mac"><Accelerator><KeyCombo accKeys="Alt" AccelChar="L" bUseVirtual="false"/><MenuItem><MacroRef MenuMacroID="line"/></MenuItem></Accelerator></MenuAccelerator>"#.into()],
    }
}

/// A panel with every part: buttons of each style, a sub-panel, a flyout,
/// a control, a launcher and a slideout.
fn ribbon_sample() -> ribbon::RibbonPanelDef {
    use ribbon::{ButtonStyle, PanelItem, PanelRow, RibbonPanelDef, SplitDef};
    let button = |style| PanelItem::Button {
        tool: place("circle", "Circle!"),
        style,
    };
    RibbonPanelDef {
        tree_name: String::new(),
        launcher_label: String::new(),
        launcher_anchor: String::new(),
        launcher_keytip: "DL".into(),
        slide_id: String::new(),
        alias: "my-draw".into(),
        title: "My \"Draw\"".into(),
        launcher: Some("DSETTINGS".into()),
        keytip: "D".into(),
        rows: vec![
            PanelRow {
                title: String::new(),
                items: vec![
                    button(ButtonStyle::LargeVertical),
                    PanelItem::sub(vec![
                        PanelRow {
                            title: String::new(),
                            items: ButtonStyle::ALL.into_iter().map(button).collect(),
                        },
                        PanelRow::default(),
                    ]),
                    PanelItem::Split(SplitDef {
                        keytip: String::new(),
                        id: "f.line".into(),
                        title: "Line".into(),
                        tools: vec![place("line", ""), place("pline", "")],
                        breaks: vec![1],
                        style: ButtonStyle::SmallWithText,
                        behavior: ribbon::SplitBehavior::NoFollow,
                        image: None,
                        default: String::new(),
                    }),
                    PanelItem::Separator,
                    PanelItem::Spacer,
                    PanelItem::Control {
                        kind: ControlKind::Layer,
                        keytip: "LA".into(),
                        part_keytip: "LB".into(),
                        width: ribbon::ControlWidth {
                            min: Some(250),
                            max: None,
                        },
                    },
                ],
            },
            PanelRow {
                items: vec![button(ButtonStyle::SmallWithoutText)],
                title: String::new(),
            },
        ],
        slideout_from: Some(1),
        extra: Vec::new(),
        deleted: false,
    }
}

#[test]
fn a_slideout_after_the_last_row_survives_a_round_trip() {
    let mut file = CuiFile::default();
    let mut panel = ribbon_sample();
    panel.slideout_from = Some(panel.rows.len());
    file.ribbon_panels.push(panel);
    let back = read(&write(&file)).expect("reads back");
    assert_eq!(without_ids(back.clone()), without_ids(file));
    assert!(back.ribbon_panels[0].slideout_rows().is_empty());
}

#[test]
fn a_workspace_without_a_tab_list_is_told_from_an_empty_one() {
    let all = read(
        r#"<CustSection><Header><WorkspaceRoot><Workspace UID="w"><Name>w</Name></Workspace></WorkspaceRoot></Header></CustSection>"#,
    )
    .expect("reads");
    assert_eq!(all.workspaces[0].ribbon_tabs, None);
    let mut none = all.clone();
    none.workspaces[0].ribbon_tabs = Some(Vec::new());
    let back = read(&write(&none)).expect("reads back");
    assert_eq!(back.workspaces[0].ribbon_tabs, Some(Vec::new()));
}

#[test]
fn a_partials_panels_and_tabs_get_its_group_and_the_user_replaces_by_alias() {
    let mut partial = CuiFile {
        group: "ET".into(),
        ..CuiFile::default()
    };
    partial.ribbon_panels.push(ribbon_sample());
    partial.ribbon_tabs.push(ribbon::RibbonTabDef {
        alias: "et-tab".into(),
        panels: vec!["my-draw".into(), "elsewhere".into()],
        ..ribbon::RibbonTabDef::default()
    });
    let mut user = CuiFile::default();
    let mut mine = ribbon_sample();
    mine.title = "Replaced".into();
    mine.alias = "ET:my-draw".into();
    user.ribbon_panels.push(mine);
    let cui = merge::Cui::new(main_cui().clone(), vec![partial], user);
    let resolved = cui.resolved();
    let tab = resolved.ribbon_tab("ET:et-tab").expect("prefixed tab");
    assert_eq!(
        tab.panels,
        vec!["ET:my-draw".to_string(), "elsewhere".to_string()]
    );
    assert_eq!(
        resolved
            .ribbon_panel("ET:my-draw")
            .map(|p| p.title.as_str()),
        Some("Replaced")
    );
    assert!(
        resolved.ribbon_tab(ribbon::MY_TOOLS).is_some(),
        "shipped My Tools tab"
    );
}

#[test]
fn every_item_kind_survives_a_round_trip() {
    let file = sample();
    let text = write(&file);
    let back = read(&text).expect("reads back");
    assert_eq!(without_ids(back.clone()), without_ids(file));
    // Writing again gives the same text.
    assert_eq!(write(&back), text);
    // Every choice for the Quick Access Toolbar too.
    for qat in WsQat::ALL {
        let mut file = sample();
        file.workspaces[0].qat = qat;
        let back = read(&write(&file)).expect("reads back");
        assert_eq!(back.workspaces[0].qat, qat);
    }
    // Each place got an id from where it is.
    let ToolbarItem::Tool(line) = &back.toolbars[0].items[0] else {
        panic!("a tool")
    };
    assert_eq!(line.id, "TB_Draw.line");
}

#[test]
fn macros_with_markup_and_whitespace_are_escaped() {
    let text = write(&sample());
    assert!(text.contains("<Command>^C^C_LINE 0,0&#10;1,1&#9;</Command>"));
    assert!(
        text.contains("<HelpString>Does &quot;things&quot; &lt;fast&gt; &amp; well</HelpString>")
    );
    assert!(text.contains("<Name>&amp;File</Name>"));
}

/// What OCS does not use (an unknown toolbar item, a root, a header part,
/// a docked panel, a shortcut no menu shows) is kept where it was.
#[test]
fn an_unknown_element_survives_a_save() {
    let text = r#"<?xml version="1.0"?>
<CustSection>
  <Header>
    <LSPFiles><Path>a.lsp</Path></LSPFiles>
    <WorkspaceRoot>
      <Workspace UID="w" MenuBar="off">
        <Name>w</Name>
        <WSESWRoot><WSESW Display="yes" ClassName="PROPERTIES"/><WSESW Display="yes" ClassName="RIBBON"/></WSESWRoot>
      </Workspace>
    </WorkspaceRoot>
  </Header>
  <MenuGroup Name="Later">
    <MenuRoot>
      <AcceleratorRoot>
        <MenuAccelerator><Accelerator><KeyCombo accKeys="Ctrl" AccelChar="L" bUseVirtual="false"/><MenuItem><MacroRef MenuMacroID="line"/></MenuItem></Accelerator></MenuAccelerator>
      </AcceleratorRoot>
      <ToolbarRoot>
        <Toolbar ToolbarOrient="floating" ToolbarVisible="show" UID="t">
          <Alias>t</Alias><Name>T</Name>
          <ToolbarButton><MenuItem><MacroRef MenuMacroID="line"/></MenuItem></ToolbarButton>
          <ToolbarControl Control="GaugeControl"/>
        </Toolbar>
      </ToolbarRoot>
      <QuadRoot><QuadTab ID="q"/></QuadRoot>
    </MenuRoot>
  </MenuGroup>
</CustSection>
"#;
    let file = read(text).expect("reads");
    assert_eq!(
        file.toolbars[0].items[1],
        ToolbarItem::Kept(r#"<ToolbarControl Control="GaugeControl"/>"#.into())
    );
    assert_eq!(file.workspaces[0].ribbon, Tristate::On);
    assert_eq!(file.workspaces[0].panels[0].id, "PROPERTIES");
    assert_eq!(file.workspaces[0].panels[0].display, Tristate::On);
    assert_eq!(file.extra.len(), 2, "{:?}", file.extra);
    // A key of a command no menu shows is the command's all the same.
    assert_eq!(file.keys_of("line"), ["Ctrl+L"]);
    let saved = write(&file);
    let again = read(&saved).expect("reads the saved file");
    assert_eq!(again, file);
    assert!(
        saved.contains("<QuadRoot><QuadTab ID=\"q\"/></QuadRoot>"),
        "{saved}"
    );
    assert!(saved.contains("AccelChar=\"L\""), "{saved}");
}

#[test]
fn a_broken_file_reports_its_line() {
    let text = "<CustSection>\n  <MenuGroup Name=\"x\">\n    <MacroGroup Name=\"g\"><MenuMacro><Macro/></MenuMacro></MacroGroup>\n  </MenuGroup>\n</CustSection>";
    let err = read(text).expect_err("a command needs an id");
    assert_eq!(err.line, 3);
    assert!(err.message.contains("UID"), "{}", err.message);

    let err =
        read("<CustSection>\n<MenuGroup Name=\"a\">\n</CustSection>").expect_err("unbalanced");
    assert!(err.line >= 2, "{err}");

    let err = read("<CustSection><MenuGroup><MenuRoot><RibbonRoot>\n<RibbonPanelSourceCollection>\n<RibbonPanelSource Text=\"p\"/>\n</RibbonPanelSourceCollection></RibbonRoot></MenuRoot></MenuGroup></CustSection>")
        .expect_err("a panel needs an id");
    assert_eq!(err.line, 3);

    assert!(read("<colorBook/>").is_err());
}

#[test]
fn deep_nesting_is_refused_before_parsing() {
    let mut text = String::from("<CustSection>");
    for _ in 0..100 {
        text.push_str("<PopMenu UID=\"m\">");
    }
    for _ in 0..100 {
        text.push_str("</PopMenu>");
    }
    text.push_str("</CustSection>");
    let err = read(&text).expect_err("too deep");
    assert_eq!(err.line, 0);
}

#[test]
fn keys_round_trip() {
    for kind in ControlKind::ALL {
        assert_eq!(ControlKind::from_key(kind.key()), Some(kind));
    }
    for pos in ToolbarPos::ALL {
        assert_eq!(ToolbarPos::from_key(pos.key()), Some(pos));
    }
    for size in ButtonSize::ALL {
        assert_eq!(ButtonSize::from_key(size.key()), Some(size));
        assert_eq!(ButtonSize::from_index(size.index().into()), Some(size));
    }
    assert_eq!(
        Image::from_attr("file:/a.svg"),
        Some(Image::File("/a.svg".into()))
    );
    assert_eq!(Image::from_attr(" "), None);
}

mod merging {
    use super::super::merge::{group_alias, Cui};
    use super::super::store;
    use super::*;

    fn toolbar(alias: &str, items: Vec<ToolbarItem>) -> Toolbar {
        Toolbar {
            alias: alias.into(),
            title: alias.into(),
            items,
            ..Toolbar::default()
        }
    }

    fn line() -> ToolbarItem {
        ToolbarItem::Tool(Tool {
            id: "t.line".into(),
            title: "Line".into(),
            command: "LINE".into(),
            small: Some(Image::Builtin("draw/line".into())),
            ..Tool::default()
        })
    }

    fn base() -> CuiFile {
        CuiFile {
            group: "OCS".into(),
            toolbars: vec![toolbar("TB_Draw", vec![line()]), toolbar("TB_Zoom", vec![])],
            ..CuiFile::default()
        }
    }

    fn partial() -> CuiFile {
        CuiFile {
            group: "ET".into(),
            toolbars: vec![
                toolbar(
                    "Blocks",
                    vec![ToolbarItem::Flyout(Flyout {
                        id: "f".into(),
                        title: "More".into(),
                        target: "more".into(),
                        own_icon: None,
                    })],
                ),
                toolbar("more", vec![line()]),
            ],
            workspaces: vec![Workspace {
                name: "et".into(),
                toolbars: vec![
                    WorkspaceToolbar {
                        alias: "Blocks".into(),
                        ..WorkspaceToolbar::default()
                    },
                    WorkspaceToolbar {
                        alias: "TB_Draw".into(),
                        ..WorkspaceToolbar::default()
                    },
                ],
                ..Workspace::default()
            }],
            ..CuiFile::default()
        }
    }

    fn aliases(cui: &Cui) -> Vec<String> {
        cui.resolved()
            .toolbars
            .iter()
            .map(|t| t.alias.clone())
            .collect()
    }

    #[test]
    fn a_partial_is_prefixed_and_its_own_references_follow() {
        let cui = Cui::new(base(), vec![partial()], CuiFile::default());
        assert_eq!(
            aliases(&cui),
            ["TB_Draw", "TB_Zoom", "ET:Blocks", "ET:more"]
        );
        let blocks = cui.resolved().toolbar("et:blocks").expect("prefixed");
        let ToolbarItem::Flyout(flyout) = &blocks.items[0] else {
            panic!("a flyout")
        };
        assert_eq!(flyout.target, "ET:more");
        assert_eq!(flyout.id, "ET:f");
        let workspace = cui.resolved().workspace("et").expect("workspace");
        let shown: Vec<&str> = workspace
            .toolbars
            .iter()
            .map(|t| t.alias.as_str())
            .collect();
        // A main toolbar it shows keeps its alias.
        assert_eq!(shown, ["ET:Blocks", "TB_Draw"]);
        assert_eq!(group_alias("ET", "et:x"), "et:x");
    }

    /// A partial file's workspace shows the partial's own File menu, and
    /// a workspace of the user's that knew the main menus does not take the
    /// partial's menus in as newer ones.
    #[test]
    fn a_partial_keeps_its_menus_to_its_own_workspaces() {
        let menu = |alias: &str, title: &str| Menu {
            alias: alias.into(),
            title: title.into(),
            ..Menu::default()
        };
        let mut main = CuiFile {
            menus: vec![menu("mnFile", "File")],
            ..CuiFile::default()
        };
        let mut ours = Workspace::named("Classic", "wsClassic");
        ours.menus = Some(vec![WsRef::new("mnFile")]);
        main.workspaces.push(ours.clone());
        let mut theirs = CuiFile {
            group: "OTHER".into(),
            menus: vec![menu("mnFile", "&File")],
            ..CuiFile::default()
        };
        let mut drafting = Workspace::named("Drafting", "wsDrafting");
        drafting.menus = Some(vec![WsRef::new("mnFile")]);
        theirs.workspaces.push(drafting);
        let mut user = CuiFile::default();
        ours.known_menus = vec!["mnFile".into()];
        user.workspaces.push(ours);
        let cui = Cui::new(main, vec![theirs], user);
        let ids = |name: &str| -> Vec<String> {
            let workspace = cui.resolved().workspace(name).expect("there");
            workspace
                .menus
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|r| r.id)
                .collect()
        };
        assert_eq!(ids("Drafting"), ["OTHER:mnFile"]);
        assert_eq!(ids("Classic"), ["mnFile"]);
    }

    /// Toolboxes merge: a partial file's are its own (prefixed), the
    /// user's order, rename and removal win, a moved command leaves its old
    /// toolbox, and a toolbox of the user's own comes after the main ones.
    #[test]
    fn toolboxes_merge_by_owner() {
        use crate::ui::cui::command::CommandDef;
        use crate::ui::cui::Toolbox;
        let command = |id: &str, group: &str| CommandDef {
            id: id.into(),
            name: id.into(),
            macro_: id.into(),
            group: group.into(),
            ..CommandDef::default()
        };
        let toolbox = |name: &str, order: &[&str]| Toolbox {
            name: name.into(),
            order: order.iter().map(|s| s.to_string()).collect(),
            ..Toolbox::default()
        };
        let main = CuiFile {
            commands: vec![
                command("a", "Draw"),
                command("b", "Draw"),
                command("c", "Edit"),
            ],
            toolboxes: vec![
                toolbox("Draw", &["a", "b"]),
                toolbox("Edit", &["c"]),
                toolbox("Old", &[]),
            ],
            ..CuiFile::default()
        };
        let theirs = CuiFile {
            group: "ET".into(),
            commands: vec![command("x", "Draw")],
            toolboxes: vec![toolbox("Draw", &["x"])],
            ..CuiFile::default()
        };
        let user = CuiFile {
            // b moved to Edit.
            commands: vec![command("b", "Edit")],
            toolboxes: vec![
                Toolbox {
                    was: "Edit".into(),
                    ..toolbox("Changes", &["b", "c"])
                },
                Toolbox {
                    deleted: true,
                    ..toolbox("Old", &[])
                },
                toolbox("Mine", &[]),
            ],
            ..CuiFile::default()
        };
        let cui = Cui::new(main, vec![theirs], user);
        let resolved = cui.resolved();
        let ids = |name: &str| -> Vec<String> {
            resolved
                .toolbox_tools(name)
                .iter()
                .map(|c| c.id.clone())
                .collect()
        };
        assert_eq!(
            resolved.toolbox_names(),
            ["Draw", "Changes", "Mine", "ET:Draw"]
        );
        assert_eq!(ids("Draw"), ["a"]);
        assert_eq!(ids("Changes"), ["b", "c"]);
        assert_eq!(ids("ET:Draw"), ["ET:x"]);
    }

    /// A workspace that shows every menu shows OCS's and the user's, not a
    /// partial file's; one of the partial's that lists none shows them all.
    #[test]
    fn every_menu_means_ours_with_a_partial_loaded() {
        let menu = |alias: &str| Menu {
            alias: alias.into(),
            title: alias.into(),
            ..Menu::default()
        };
        let mut main = CuiFile {
            menus: vec![menu("mnFile")],
            ..CuiFile::default()
        };
        main.workspaces.push(Workspace::named("Ribbon", "wsRibbon"));
        let mut theirs = CuiFile {
            group: "OTHER".into(),
            menus: vec![menu("mnTools")],
            ..CuiFile::default()
        };
        theirs
            .workspaces
            .push(Workspace::named("Drafting", "wsDrafting"));
        let user = CuiFile {
            menus: vec![menu("mnMine")],
            ..CuiFile::default()
        };
        let cui = Cui::new(main, vec![theirs], user);
        let ids = |name: &str| -> Vec<String> {
            let menus = cui.resolved().workspace(name).unwrap().menus.clone();
            menus.unwrap().into_iter().map(|r| r.id).collect()
        };
        assert_eq!(ids("Ribbon"), ["mnFile", "mnMine"]);
        assert_eq!(ids("Drafting"), ["OTHER:mnTools"]);
        assert!(cui.from_partial("other:mnTools") && !cui.from_partial("mnFile"));
    }

    #[test]
    fn the_user_file_wins_and_unloading_removes_a_group() {
        let user = CuiFile {
            toolbars: vec![
                toolbar("TB_Draw", vec![ToolbarItem::Separator]),
                toolbar("ET:Blocks", vec![]),
                toolbar("mine", vec![line()]),
            ],
            qat: Some(QatDef {
                items: vec![line()],
            }),
            ..CuiFile::default()
        };
        let mut cui = Cui::new(base(), vec![partial()], user);
        let resolved = cui.resolved();
        assert_eq!(
            resolved.toolbar("TB_Draw").unwrap().items,
            [ToolbarItem::Separator]
        );
        assert!(resolved.toolbar("ET:Blocks").unwrap().items.is_empty());
        assert_eq!(
            aliases(&cui),
            ["TB_Draw", "TB_Zoom", "ET:Blocks", "ET:more", "mine"]
        );
        assert_eq!(cui.resolved().qat.as_ref().unwrap().items.len(), 1);

        assert!(cui.unload_partial("et"));
        // The user's override of a partial toolbar stays, the rest goes.
        assert_eq!(aliases(&cui), ["TB_Draw", "TB_Zoom", "ET:Blocks", "mine"]);
        assert!(!cui.unload_partial("et"));

        // Loading a group again replaces it.
        assert!(!cui.load_partial(partial()));
        assert!(cui.load_partial(partial()));
        assert_eq!(cui.partials().len(), 1);
    }

    #[test]
    fn the_store_round_trips_and_a_broken_user_file_falls_back() {
        let user = CuiFile {
            toolbars: vec![toolbar("mine", vec![line()])],
            ..CuiFile::default()
        };
        store::save_user(&user).expect("saves");
        store::save_partials(&[partial()]).expect("saves partials");
        let loaded = store::load();
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        // Its tool now refers to the command it was written out as.
        let mine = loaded.cui.resolved().toolbar("mine").expect("mine");
        match (&mine.items[..], &user.toolbars[0].items[..]) {
            ([ToolbarItem::Tool(read)], [ToolbarItem::Tool(saved)]) => {
                assert!(!read.cmd.is_empty());
                assert_eq!(
                    (&read.title, &read.command, &read.small),
                    (&saved.title, &saved.command, &saved.small)
                );
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(loaded.cui.partials().len(), 1);
        assert!(loaded.cui.resolved().toolbar("ET:Blocks").is_some());

        let folder = crate::config::config_dir().unwrap().join("cui");
        std::fs::write(folder.join("user.cui"), "<CustSection>").unwrap();
        let loaded = store::load();
        assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
        assert!(loaded.cui.user().toolbars.is_empty());
        assert_eq!(
            loaded.cui.resolved().toolbars.len(),
            main_cui().toolbars.len() + 2
        );

        store::save_user(&CuiFile::default()).expect("removes");
        assert!(!folder.join("user.cui").exists());

        // A file holding only a changed command, or only a right-click
        // menu of the user's, is a file: kept, and read back.
        let only = CuiFile {
            commands: vec![command::CommandDef {
                id: "line".into(),
                name: "Line".into(),
                macro_: "LINE".into(),
                small: Some(Image::Builtin("mine".into())),
                ..command::CommandDef::default()
            }],
            shortcut_menus: vec![Menu {
                alias: "OBJECT_CIRCLE".into(),
                title: "Circle Object".into(),
                ..Menu::default()
            }],
            ..CuiFile::default()
        };
        store::save_user(&only).expect("saves");
        assert!(folder.join("user.cui").exists());
        let loaded = store::load();
        assert_eq!(loaded.cui.user().commands, only.commands);
        assert!(loaded.cui.user().shortcut_menu("OBJECT_CIRCLE").is_some());

        // A file that cannot be read is kept aside before it is written over.
        std::fs::write(folder.join("user.cui"), "<CustSection>").unwrap();
        let _ = store::load();
        assert!(folder.join("user.cui.bak").exists());
        let _ = std::fs::remove_file(folder.join("user.cui.bak"));

        // Two groups whose names make the same file name get a file each.
        let group = |name: &str| CuiFile {
            group: name.into(),
            toolbars: vec![toolbar("t", vec![line()])],
            ..CuiFile::default()
        };
        store::save_partials(&[group("ET Tools"), group("ET_Tools")]).expect("saves");
        let groups: Vec<String> = store::load()
            .cui
            .partials()
            .iter()
            .map(|p| p.group.clone())
            .collect();
        assert_eq!(groups, ["ET Tools", "ET_Tools"]);

        // Changes that are not in the file a partial file came from are
        // known after a restart too; written to it, they are in it. A file
        // with everything in it reads back as it was written.
        let mut all = main_cui().clone();
        all.group = "ET".into();
        for file in [partial(), all] {
            let mut cui = Cui::new(main_cui().clone(), vec![file], CuiFile::default());
            cui.set_origin("et", Some("/office/et.cui".into()), "print".into());
            store::save_loaded(&cui).expect("saves");
            let mut cui = store::load().cui;
            assert!(!cui.unsaved("ET"));
            assert_eq!(cui.origins()["et"].path.as_deref(), Some("/office/et.cui"));
            let mut edited = cui.partials().to_vec();
            edited[0].toolbars[0].title = "Changed".into();
            cui.set_edited(cui.user().clone(), edited);
            store::save_loaded(&cui).expect("saves");
            let mut cui = store::load().cui;
            assert!(cui.unsaved("ET"));
            cui.set_origin("ET", Some("/office/et.cui".into()), "print".into());
            assert!(!cui.unsaved("ET"));
        }

        store::save_user(&CuiFile::default()).expect("removes");
        store::save_loaded(&Cui::shipped()).expect("clears");
        assert!(!folder.join("partials-from.json").exists());
        assert!(store::load().cui.partials().is_empty());
    }
}

/// A flyout's toolbar is a toolbar like any other, as in the files other
/// CAD programs write, and the toolbar list offers it.
#[test]
fn a_flyouts_toolbar_is_an_ordinary_toolbar() {
    let file = read(
        r#"<CustSection><MenuGroup Name="OCS"><MenuRoot><ToolbarRoot>
  <Toolbar ToolbarOrient="floating" ToolbarVisible="hide" UID="fly-x">
    <Alias>fly-x</Alias><Name>X</Name>
    <ToolbarButton><MenuItem><MacroRef MenuMacroID="line"/></MenuItem></ToolbarButton>
  </Toolbar>
</ToolbarRoot></MenuRoot></MenuGroup></CustSection>"#,
    )
    .expect("reads");
    let toolbar = file.toolbar("fly-x").expect("the toolbar");
    assert!(!toolbar.display);
    let groups = crate::ui::toolbars::menu::groups(&file, &[]);
    assert!(groups[0].1.iter().any(|(alias, _)| alias == "fly-x"));
}

mod commands {
    use super::super::command::{adopt, id_for, places_of, plain_name, CommandDef};
    use super::super::merge::Cui;
    use super::super::xml::write;
    use super::super::*;

    fn whole(id: &str, title: &str, command: &str) -> Tool {
        Tool {
            id: id.into(),
            title: title.into(),
            command: command.into(),
            ..Tool::default()
        }
    }

    fn bar(alias: &str, tools: Vec<Tool>) -> Toolbar {
        Toolbar {
            alias: alias.into(),
            title: alias.into(),
            items: tools.into_iter().map(ToolbarItem::Tool).collect(),
            ..Toolbar::default()
        }
    }

    #[test]
    fn ids_come_from_the_macro_and_stay_unique() {
        assert_eq!(id_for("^C^C_ZOOM _E", |_| false), "zoom_e");
        assert_eq!(id_for("LINE", |id| id == "line"), "line_2");
        assert_eq!(id_for("  ", |_| false), "command");
        assert_eq!(plain_name("&File && Edit"), "File & Edit");
    }

    /// Identical copies become one command; a differing title stays the
    /// place's label; a picture one copy lacks is no difference.
    #[test]
    fn copies_of_a_command_become_one() {
        let mut file = CuiFile {
            toolbars: vec![bar(
                "draw",
                vec![
                    whole("a", "Open", "OPEN"),
                    Tool {
                        small: Some(Image::Builtin("plot".into())),
                        ..whole("b", "Plot", "PLOT")
                    },
                ],
            )],
            menus: vec![Menu {
                alias: "file".into(),
                items: vec![
                    MenuItem::Item(whole("c", "&Open...", "OPEN")),
                    MenuItem::Item(whole("d", "Plot", "plot")),
                ],
                ..Menu::default()
            }],
            ..CuiFile::default()
        };
        let kept = adopt(&mut file, &[]);
        assert!(kept.is_empty());
        assert_eq!(file.commands.len(), 2);
        let MenuItem::Item(open) = &file.menus[0].items[0] else {
            panic!("an item")
        };
        assert_eq!(
            (open.cmd.as_str(), open.label.as_str()),
            ("open", "&Open...")
        );
        let MenuItem::Item(plot) = &file.menus[0].items[1] else {
            panic!("an item")
        };
        assert_eq!(plot.cmd, "plot");
        assert!(plot.label.is_empty());
        // The menu item shows the picture its command has.
        assert_eq!(plot.small, Some(Image::Builtin("plot".into())));
    }

    /// A copy whose picture differs gets a command of its own, and is
    /// reported.
    #[test]
    fn a_copy_with_another_picture_is_kept_apart() {
        let mut file = CuiFile {
            toolbars: vec![bar(
                "draw",
                vec![
                    Tool {
                        small: Some(Image::Builtin("a".into())),
                        ..whole("a", "Line", "LINE")
                    },
                    Tool {
                        small: Some(Image::Builtin("b".into())),
                        ..whole("b", "Line", "LINE")
                    },
                ],
            )],
            ..CuiFile::default()
        };
        let kept = adopt(&mut file, &[]);
        assert_eq!(file.commands.len(), 2);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "line_2");
    }

    /// A user file whose tools are written out whole (as an edit makes
    /// them) refers to the shipped commands where they agree, and is
    /// written as references.
    #[test]
    fn an_older_user_file_refers_to_the_shipped_commands() {
        let user = CuiFile {
            toolbars: vec![Toolbar {
                alias: "mine".into(),
                title: "Mine".into(),
                display: true,
                items: vec![
                    ToolbarItem::Tool(whole("mine.line", "Line", "LINE")),
                    ToolbarItem::Tool(Tool {
                        help: "Zooms.".into(),
                        ..whole("mine.z", "Zoom E", "ZOOM E")
                    }),
                ],
                ..Toolbar::default()
            }],
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), Vec::new(), user);
        let mine = cui.resolved().toolbar("mine").expect("mine");
        let ToolbarItem::Tool(line) = &mine.items[0] else {
            panic!("a tool")
        };
        assert_eq!(line.cmd, "line");
        let shipped = main_cui().command("line").expect("LINE is shipped");
        assert_eq!(line.small, shipped.small);
        assert_eq!(line.title, shipped.name);
        assert!(cui.user().commands.iter().all(|c| c.id != "line"));
        let text = write(cui.user());
        assert!(text.contains(r#"<MacroRef MenuMacroID="line"/>"#), "{text}");
        assert!(!text.contains(r#"<MenuMacro UID="line">"#), "{text}");
        // ZOOM E's help differs from the shipped command's: it got its own,
        // and that is reported once.
        let kept: Vec<&str> = cui
            .kept_apart()
            .iter()
            .map(|(_, k)| k.macro_.as_str())
            .collect();
        assert_eq!(kept, ["ZOOM E"]);
    }

    /// A tool of the user's whose macro only a partial file's command has
    /// gets a command of its own: it keeps working when the partial is
    /// unloaded.
    #[test]
    fn a_users_tool_never_depends_on_a_partial() {
        let partial = CuiFile {
            group: "ET".into(),
            toolbars: vec![bar(
                "blocks",
                vec![whole("b.x", "Group Tool", "ETGROUPTOOL")],
            )],
            ..CuiFile::default()
        };
        let user = CuiFile {
            toolbars: vec![bar("mine", vec![whole("m.x", "Group Tool", "ETGROUPTOOL")])],
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), vec![partial], user);
        let ToolbarItem::Tool(tool) = &cui.resolved().toolbar("mine").unwrap().items[0] else {
            panic!("a tool")
        };
        assert!(!tool.cmd.starts_with("ET:"), "{}", tool.cmd);
        assert!(cui.user().command(&tool.cmd).is_some());
        assert!(cui.base_commands().iter().any(|c| c.id.starts_with("ET:")));
    }

    /// An override of a shipped command in the user's file changes every
    /// place that uses it.
    #[test]
    fn an_overridden_command_shows_everywhere() {
        let user = CuiFile {
            commands: vec![CommandDef {
                id: "open".into(),
                name: "Open drawing".into(),
                macro_: "OPEN".into(),
                small: Some(Image::Builtin("mine".into())),
                ..CommandDef::default()
            }],
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), Vec::new(), user);
        let resolved = cui.resolved();
        let ToolbarItem::Tool(button) = resolved
            .toolbar("TB_Standard")
            .and_then(|t| {
                t.items
                    .iter()
                    .find(|i| matches!(i, ToolbarItem::Tool(t) if t.cmd == "open"))
            })
            .expect("Standard has Open")
        else {
            panic!("a tool")
        };
        assert_eq!(button.title, "Open drawing");
        assert_eq!(button.small, Some(Image::Builtin("mine".into())));
        assert!(places_of(resolved, "open").len() >= 3);
    }

    /// Each place a command is in says what it is, and points at the
    /// button or item there that runs it.
    #[test]
    fn a_command_s_places_say_what_they_are_and_where() {
        use super::super::command::{uses_of, PlaceAt, PlaceKind};
        use super::super::ribbon::{row_at, PanelItem, SplitEntry};
        let file = main_cui();
        let places = uses_of(file, "union");
        let kinds: Vec<PlaceKind> = places.iter().map(|p| p.kind).collect();
        assert!(kinds.contains(&PlaceKind::Toolbar), "{kinds:?}");
        assert!(kinds.contains(&PlaceKind::RibbonPanel), "{kinds:?}");
        for place in &places {
            let tool = match &place.at {
                PlaceAt::Toolbar(alias, index) => match &file.toolbar(alias).unwrap().items[*index]
                {
                    ToolbarItem::Tool(tool) => tool.clone(),
                    other => panic!("{other:?}"),
                },
                PlaceAt::Panel(alias, path, index, entry) => {
                    let panel = file
                        .ribbon_panels
                        .iter()
                        .find(|p| &p.alias == alias)
                        .unwrap();
                    match (&row_at(&panel.rows, path).unwrap().items[*index], entry) {
                        (PanelItem::Button { tool, .. }, None) => tool.clone(),
                        (PanelItem::Split(split), Some(entry)) => match &split.entries()[*entry] {
                            SplitEntry::Tool(tool) => tool.as_ref().clone(),
                            SplitEntry::Separator => panic!("a separator"),
                        },
                        other => panic!("{other:?}"),
                    }
                }
                PlaceAt::Menu(alias, path) => {
                    let menu = file
                        .menu(alias)
                        .or_else(|| file.shortcut_menu(alias))
                        .unwrap();
                    let mut items = &menu.items;
                    let (last, parents) = path.split_last().unwrap();
                    for index in parents {
                        let MenuItem::Sub(sub) = &items[*index] else {
                            panic!("a submenu")
                        };
                        items = &sub.items;
                    }
                    let MenuItem::Item(tool) = &items[*last] else {
                        panic!("an item")
                    };
                    tool.clone()
                }
                PlaceAt::Qat(_) | PlaceAt::DoubleClick(_) | PlaceAt::MouseButton(..) => continue,
            };
            assert!(tool.cmd.eq_ignore_ascii_case("union"), "{place:?}");
        }
    }
}

mod shortcut_menus {
    use super::super::shortcut::{self, migrate, object_kind};
    use super::super::xml::{read, write};
    use super::super::*;
    use crate::ui::popup::context_menu::MenuCustomization;

    fn shipped(alias: &str) -> Menu {
        main_cui().shortcut_menu(alias).cloned().expect(alias)
    }

    fn commands(menu: &Menu) -> Vec<String> {
        menu.items
            .iter()
            .map(|item| match item {
                MenuItem::Item(tool) => tool.command.clone(),
                MenuItem::Sub(sub) => format!("{} >", sub.alias),
                MenuItem::Separator => "---".into(),
                MenuItem::Kept(text) => text.clone(),
            })
            .collect()
    }

    /// Every fixed menu is shipped, and each object menu names a listed
    /// kind of object.
    #[test]
    fn the_shipped_file_has_every_right_click_menu() {
        let file = main_cui();
        for alias in shortcut::FIXED {
            assert!(file.shortcut_menu(alias).is_some(), "{alias}");
        }
        // A menu can answer to several kinds (the arrays, the surfaces).
        let objects: Vec<&str> = file
            .shortcut_menus
            .iter()
            .flat_map(Menu::answers)
            .filter(|alias| object_kind(alias).is_some())
            .collect();
        assert!(objects.len() >= 38, "{}", objects.len());
        for alias in objects {
            let (kind, _) = object_kind(alias).unwrap();
            assert!(
                shortcut::OBJECT_KINDS.iter().any(|(k, _)| *k == kind),
                "{alias}"
            );
        }
        assert_eq!(commands(&shipped(shortcut::COMMAND))[..2], [";", "^C"]);
        // Was `object_menus_hold_their_submenus`.
        {
            let file = crate::ui::cui::main_cui().clone();
            let subs = |alias: &str| -> Vec<String> {
                file.shortcut_menu(alias)
                    .unwrap_or_else(|| panic!("{alias} is shipped"))
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        MenuItem::Sub(sub) => Some(sub.title.clone()),
                        _ => None,
                    })
                    .collect()
            };
            assert_eq!(
                subs("OBJECT_DIMENSION"),
                ["Dimension E&dit", "Annotative O&bject Scale"]
            );
            for alias in [
                "OBJECT_HATCH",
                "OBJECT_MTEXT",
                "OBJECT_LEADER",
                "OBJECTS_DIMENSION",
            ] {
                assert_eq!(subs(alias), ["Annotative O&bject Scale"], "{alias}");
            }
            assert!(file.menu("cmObjectDimensionEdit").is_none());
            assert!(!file
                .menus
                .iter()
                .any(|m| m.title == "Annotative O&bject Scale"));
        }
    }

    #[test]
    fn a_shortcut_menu_round_trips_apart_from_the_menu_bar() {
        let text = write(main_cui());
        let back = read(&text).expect("reads");
        assert_eq!(back.shortcut_menus.len(), main_cui().shortcut_menus.len());
        assert!(back.menus.iter().all(|m| m.alias != shortcut::DEFAULT));
        assert!(text.contains("<Alias>CMEDIT</Alias>"));
    }

    /// The old idle menu's changes: hidden rows (inside a submenu too) go,
    /// own commands come after the first separator, in both menus.
    #[test]
    fn hidden_and_added_rows_carry_over() {
        let custom = MenuCustomization {
            hidden: vec!["Properties".into(), "PASTEBLOCK".into()],
            custom: vec![("Zoom E".into(), "ZOOM E".into())],
        };
        let (default, edit) = migrate(
            &custom,
            &shipped(shortcut::DEFAULT),
            &shipped(shortcut::EDIT),
        );
        for menu in [&default, &edit] {
            let rows = commands(menu);
            assert!(!rows.contains(&"PROPERTIES".to_string()), "{rows:?}");
            assert_eq!(rows[0], "^C^C;");
            assert_eq!(rows[1..4], ["---", "ZOOM E", "---"]);
            let Some(MenuItem::Sub(clip)) = menu
                .items
                .iter()
                .find(|i| matches!(i, MenuItem::Sub(s) if s.alias == "mnClipboard"))
            else {
                panic!("Clipboard");
            };
            assert!(clip
                .items
                .iter()
                .all(|i| !matches!(i, MenuItem::Item(t) if t.command == "PASTEBLOCK")));
        }
    }
}

/// The user's switch list wins, with its separators; a name without a
/// workspace drops out, and a main-file workspace it leaves out was
/// removed.
#[test]
fn the_switch_list_merges_with_separators() {
    let ws = |name: &str| Workspace::named(name, name);
    let main = CuiFile {
        workspaces: vec![ws("a"), ws("b")],
        ..CuiFile::default()
    };
    let user = CuiFile {
        workspaces: vec![ws("mine")],
        workspace_list: Some(vec![
            WsListEntry::workspace("b"),
            WsListEntry::separator(),
            WsListEntry::workspace("gone"),
            WsListEntry::workspace("mine"),
        ]),
        ..CuiFile::default()
    };
    let cui = merge::Cui::new(main, Vec::new(), user);
    let names: Vec<String> = cui
        .resolved()
        .switch_list()
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["b", workspace::SEPARATOR, "mine"]);
}

/// A partial file's workspaces come after the main file's behind a
/// separator, also when the user has a list of their own.
#[test]
fn a_partial_files_workspaces_follow_a_separator() {
    let ws = |name: &str| Workspace::named(name, name);
    let main = CuiFile {
        workspaces: vec![ws("a"), ws("b")],
        ..CuiFile::default()
    };
    let mut partial = CuiFile {
        group: "ET".into(),
        workspaces: vec![ws("extra")],
        ..CuiFile::default()
    };
    let names = |partial: &CuiFile, user: CuiFile| -> Vec<String> {
        let cui = merge::Cui::new(main.clone(), vec![partial.clone()], user);
        cui.resolved()
            .switch_items()
            .into_iter()
            .map(|item| {
                if item.is_separator() {
                    "-".into()
                } else {
                    item.name
                }
            })
            .collect()
    };
    assert_eq!(
        names(&partial, CuiFile::default()),
        ["a", "b", "-", "extra"]
    );
    let user = CuiFile {
        workspace_list: Some(vec![
            WsListEntry::workspace("b"),
            WsListEntry::workspace("a"),
        ]),
        ..CuiFile::default()
    };
    assert_eq!(names(&partial, user), ["b", "a", "-", "extra"]);

    // A list that still names some of the file's from an earlier time.
    partial.workspaces = vec![ws("one"), ws("two"), ws("three")];
    let user = CuiFile {
        workspace_list: Some(
            ["a", "three", "two", "b"]
                .map(WsListEntry::workspace)
                .into(),
        ),
        ..CuiFile::default()
    };
    let cui = merge::Cui::new(main.clone(), vec![partial], user);
    let list = cui.resolved().switch_list();
    let list: Vec<&str> = list.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        list,
        ["a", "b", workspace::SEPARATOR, "one", "two", "three"]
    );
}

/// A partial file's workspace with a name or an ID in use shows beside the
/// other one, its group behind its name, whatever the user does with the
/// other; the file keeps the name it gave.
#[test]
fn a_partial_files_workspace_with_a_name_in_use_shows_with_its_group() {
    let file = |group: &str, workspaces: &[(&str, &str)]| CuiFile {
        group: group.into(),
        workspaces: workspaces
            .iter()
            .map(|(id, name)| Workspace::named(*name, *id))
            .collect(),
        ..CuiFile::default()
    };
    let main = file("", &[("a", "Draft"), ("b", "Model")]);
    let load = |user: CuiFile| {
        let one = file("ONE", &[("x", "Model"), ("y", "Survey")]);
        let two = file("TWO", &[("x", "model"), ("a", "Draft")]);
        merge::Cui::new(main.clone(), vec![one, two], user)
    };
    let names = |cui: &merge::Cui| -> Vec<String> {
        let items = cui.resolved().switch_items();
        let shown = items.into_iter().filter(|item| !item.is_separator());
        shown.map(|item| item.name).collect()
    };
    let theirs = ["Model (ONE)", "Survey", "model (TWO)", "Draft (TWO)"];
    let mut cui = load(CuiFile::default());
    assert_eq!(names(&cui), [&["Draft", "Model"][..], &theirs[..]].concat());
    assert_eq!(cui.partials()[0].workspaces[0].name, "Model");
    assert_eq!(cui.workspaces_of("two"), ["model (TWO)", "Draft (TWO)"]);

    // Ours taken out: theirs keeps the name it has.
    let mut user = CuiFile::default();
    let resolved = cui.resolved().clone();
    edit_workspace::remove_entry(&mut user, &resolved, 1).unwrap();
    cui.set_user(user);
    assert_eq!(names(&cui), [&["Draft"][..], &theirs[..]].concat());

    // Theirs taken out goes from its own file only.
    let id = cui.resolved().workspace("Draft (TWO)").unwrap().uid();
    let mut partials = cui.partials().to_vec();
    assert!(partial::delete_workspace(&mut partials, id));
    assert_eq!(partials[1].workspaces.len(), 1);
    assert_eq!(partials[0].workspaces.len(), 2);
}

/// The default workspace is the one marked so, else the first.
#[test]
fn the_default_workspace_is_marked_or_first() {
    let mut file = CuiFile {
        workspaces: vec![Workspace::named("a", "a"), Workspace::named("b", "b")],
        ..CuiFile::default()
    };
    assert_eq!(file.default_workspace().map(|w| w.name.as_str()), Some("a"));
    file.workspaces[1].default = true;
    assert_eq!(file.default_workspace().map(|w| w.name.as_str()), Some("b"));
}

/// The switch lists skip hidden workspaces and doubled or trailing
/// separators, and carry each workspace's description.
#[test]
fn switch_items_follow_the_list() {
    use super::{Workspace, WsListEntry};
    let mut file = super::CuiFile::default();
    for name in ["a", "b", "c"] {
        let mut w = Workspace::named(name, name);
        w.description = format!("about {name}");
        file.workspaces.push(w);
    }
    let mut hidden = WsListEntry::workspace("b");
    hidden.display = false;
    file.workspace_list = Some(vec![
        WsListEntry::separator(),
        WsListEntry::workspace("a"),
        WsListEntry::separator(),
        hidden,
        WsListEntry::separator(),
        WsListEntry::workspace("c"),
        WsListEntry::separator(),
    ]);
    let items = file.switch_items();
    let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["a", "", "c"]);
    assert_eq!(items[2].description, "about c");
}

/// A main file with workspaces `ws` and menus `menus`.
fn shipped_with(ws: &[&str], menus: &[&str]) -> super::CuiFile {
    let mut file = super::CuiFile::default();
    for name in ws {
        file.workspaces.push(super::Workspace::named(*name, *name));
    }
    for alias in menus {
        file.menus.push(super::Menu {
            alias: alias.to_string(),
            title: alias.to_string(),
            ..super::Menu::default()
        });
    }
    file
}

/// A workspace the main file gets after the user wrote their switch list
/// shows, after the one before it; one the user deleted stays deleted.
#[test]
fn a_later_shipped_workspace_joins_an_edited_switch_list() {
    use super::merge::Cui;
    let old = shipped_with(&["a", "b", "c"], &[]);
    let cui = Cui::new(old, Vec::new(), super::CuiFile::default());
    let mut user = super::CuiFile::default();
    // Delete "b" and put "c" first.
    super::edit_workspace::remove_entry(&mut user, cui.resolved(), 1).unwrap();
    let resolved = Cui::new(
        shipped_with(&["a", "b", "c"], &[]),
        Vec::new(),
        user.clone(),
    );
    super::edit_workspace::move_entry(&mut user, resolved.resolved(), 1, 0).unwrap();
    let text = super::xml::write(&user);
    let user = super::xml::read(&text).unwrap();
    assert_eq!(user.workspace_known.len(), 3);
    // The next release adds "n" after "a".
    let new = Cui::new(shipped_with(&["a", "n", "b", "c"], &[]), Vec::new(), user);
    let names: Vec<String> = new
        .resolved()
        .switch_list()
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["c", "a", "n"]);
}

/// A workspace that lists its menus and tabs gets a menu or tab that came
/// later; one it took out stays out.
#[test]
fn a_later_menu_and_tab_join_a_workspace_that_lists_its_own() {
    use super::merge::Cui;
    use super::WsRef;
    let mut cui = Cui::new(
        shipped_with(&["a"], &["file", "edit", "view"]),
        Vec::new(),
        Default::default(),
    );
    cui.set_shipped_tabs(vec!["home".into(), "draw".into()]);
    let mut user = super::CuiFile::default();
    super::edit::edit_workspace(&mut user, cui.resolved(), "a", |w| {
        w.menus = Some(vec![WsRef::new("file"), WsRef::new("view")]);
        w.ribbon_tabs = Some(vec![WsRef::new("home")]);
    })
    .unwrap();
    let user = super::xml::read(&super::xml::write(&user)).unwrap();
    // The next release adds a menu "tools" after "edit" and a tab "mesh".
    let mut next = Cui::new(
        shipped_with(&["a"], &["file", "edit", "tools", "view"]),
        Vec::new(),
        user,
    );
    next.set_shipped_tabs(vec!["home".into(), "draw".into(), "mesh".into()]);
    let w = next.resolved().workspace("a").unwrap().clone();
    let ids = |list: &Option<Vec<WsRef>>| -> Vec<String> {
        list.iter().flatten().map(|r| r.id.clone()).collect()
    };
    assert_eq!(ids(&w.menus), ["file", "tools", "view"]);
    assert_eq!(ids(&w.ribbon_tabs), ["home", "mesh"]);
}

/// A palette moved in a shipped workspace keeps its tabs following OCS: a
/// tab a later version takes out goes, the user's own tab stays. A list the
/// user changed stays theirs.
#[test]
fn a_workspaces_tabs_follow_ocs_until_the_user_changes_them() {
    use super::merge::Cui;
    use super::WsRef;
    let main = super::main_cui();
    let ids = |cui: &Cui| -> Vec<String> {
        let w = cui.resolved().workspace("3D Modeling").unwrap();
        w.ribbon_tabs
            .iter()
            .flatten()
            .map(|r| r.id.clone())
            .collect()
    };
    // The version before: another first tab.
    let mut before = main.clone();
    let shipped = before
        .workspaces
        .iter_mut()
        .find(|w| w.name == "3D Modeling");
    shipped.unwrap().ribbon_tabs.as_mut().unwrap()[0] = WsRef::new("rtDraw");
    let cui = Cui::new(before.clone(), Vec::new(), Default::default());
    let later = |change: &dyn Fn(&mut super::Workspace)| {
        let mut user = super::CuiFile::default();
        super::edit::edit_workspace(&mut user, cui.resolved(), "3D Modeling", |w| change(w))
            .unwrap();
        let user = super::xml::read(&super::xml::write(&user)).unwrap();
        ids(&Cui::new(main.clone(), Vec::new(), user))
    };
    let mut now = ids(&Cui::shipped());
    assert_eq!(later(&|w| w.panels.clear()), now);
    let own = |w: &mut super::Workspace| {
        let tabs = w.ribbon_tabs.as_mut().unwrap();
        tabs.insert(2, WsRef::new("rtMine"));
    };
    now.insert(2, "rtMine".into());
    assert_eq!(later(&own), now);
    let changed = later(&|w| {
        w.ribbon_tabs.as_mut().unwrap().pop();
    });
    assert_eq!(changed[0], "rtDraw");
}

/// The 2D workspaces come without the Model menu and take a menu of the
/// user's; a user's copy from before the Model menu does not get it.
#[test]
fn a_menu_a_shipped_workspace_leaves_out_stays_out() {
    use super::merge::Cui;
    use super::WsRef;
    let main = super::main_cui().clone();
    let mut user = super::CuiFile::default();
    user.menus.push(super::Menu {
        alias: "mnMine".into(),
        title: "Mine".into(),
        ..Default::default()
    });
    let shows = |cui: &Cui, name: &str, alias: &str| {
        let workspace = cui.resolved().workspace(name).unwrap();
        let menus = workspace.menus.as_ref();
        menus.is_none_or(|m| m.iter().any(|r| r.id == alias))
    };
    let cui = Cui::new(main.clone(), Vec::new(), user.clone());
    for (name, model) in [
        ("3D Modeling", true),
        ("3D Basics", true),
        ("Classic", false),
    ] {
        assert_eq!(shows(&cui, name, "mnModel"), model, "{name}");
        assert!(shows(&cui, name, "mnMine"), "{name}");
    }
    let mut old = main.workspace("Classic").unwrap().clone();
    old.menus = Some(vec![WsRef::new("mnFile"), WsRef::new("mnWindow")]);
    old.known_menus = vec!["mnFile".into(), "mnWindow".into()];
    user.workspaces.push(old);
    let cui = Cui::new(main, Vec::new(), user);
    assert!(!shows(&cui, "Classic", "mnModel"));
    assert!(shows(&cui, "Classic", "mnExpress"));
}

/// A plugin's ribbon tab shows in a workspace that lists its tabs, also in
/// the shipped ones, which know of no plugin; one taken out stays out.
#[test]
fn a_plugins_tab_joins_the_workspaces_until_it_is_taken_out() {
    use super::merge::Cui;
    let main = super::main_cui();
    let mut cui = Cui::new(main.clone(), Vec::new(), Default::default());
    let mut tabs: Vec<String> = main
        .ribbon_tabs
        .iter()
        .filter_map(|t| crate::ui::ribbon::native::tab_module(&t.alias))
        .collect();
    let without: Vec<_> = {
        cui.set_shipped_tabs(tabs.clone());
        cui.resolved().workspaces.clone()
    };
    tabs.push("acme.tools".into());
    cui.set_shipped_tabs(tabs.clone());
    let lists = |cui: &Cui, name: &str| {
        let workspace = cui.resolved().workspace(name).unwrap();
        let tabs = workspace.ribbon_tabs.as_ref().unwrap();
        tabs.iter().any(|t| t.id == "acme.tools")
    };
    for before in &without {
        assert!(lists(&cui, &before.name), "{}", before.name);
        let now = cui.resolved().workspace(&before.name).unwrap();
        let more = now.ribbon_tabs.as_ref().unwrap().len();
        assert_eq!(more, before.ribbon_tabs.as_ref().unwrap().len() + 1);
    }
    let name = &without[0].name;
    let mut user = super::CuiFile::default();
    super::edit::edit_workspace(&mut user, cui.resolved(), name, |w| {
        w.ribbon_tabs
            .as_mut()
            .unwrap()
            .retain(|t| t.id != "acme.tools");
    })
    .unwrap();
    let user = super::xml::read(&super::xml::write(&user)).unwrap();
    cui.set_user(user);
    assert!(!lists(&cui, name));
    assert!(lists(&cui, &without[1].name));
}

mod toolbar_ids {
    use super::super::merge::Cui;
    use super::super::xml::{read, write};
    use super::super::*;

    fn bar(alias: &str, uid: &str) -> Toolbar {
        Toolbar {
            alias: alias.into(),
            uid: uid.into(),
            title: alias.into(),
            ..Toolbar::default()
        }
    }

    /// The file's UID and the alias stay apart through a write and a read,
    /// and the toolbar is found by either.
    #[test]
    fn a_toolbar_keeps_its_id_apart_from_its_alias() {
        let mut file = CuiFile {
            toolbars: vec![bar("TB_Draw", "tbDraw")],
            ..CuiFile::default()
        };
        file.workspaces.push(Workspace::named("w", "w"));
        file.workspaces[0].toolbars.push(WorkspaceToolbar {
            alias: "TB_Draw".into(),
            ..WorkspaceToolbar::default()
        });
        let text = write(&file);
        assert!(text.contains(r#"UID="tbDraw""#), "{text}");
        assert!(text.contains("<Alias>TB_Draw</Alias>"), "{text}");
        assert!(text.contains(r#"pUID="tbDraw""#), "{text}");
        let back = read(&text).expect("reads");
        assert_eq!(back.toolbars[0].uid, "tbDraw");
        assert_eq!(back.toolbars[0].alias, "TB_Draw");
        assert_eq!(back.workspaces[0].toolbars[0].alias, "TB_Draw");
        assert!(back.toolbar("tbDraw").is_some() && back.toolbar("TB_DRAW").is_some());
    }

    /// A workspace of the user's file that names a toolbar of the main file
    /// by its ID goes by that toolbar's alias once merged.
    #[test]
    fn a_workspace_may_name_a_toolbar_of_the_file_below_by_its_id() {
        let main = CuiFile {
            toolbars: vec![bar("TB_Draw", "tbDraw")],
            ..CuiFile::default()
        };
        let mut user = CuiFile::default();
        user.workspaces.push(Workspace::named("mine", "mine"));
        user.workspaces[0].toolbars.push(WorkspaceToolbar {
            alias: "tbDraw".into(),
            ..WorkspaceToolbar::default()
        });
        let cui = Cui::new(main, Vec::new(), user);
        let shown = &cui.resolved().workspace("mine").expect("there").toolbars[0];
        assert_eq!(shown.alias, "TB_Draw");
    }
}

/// Putting a removed workspace back, then saving and reading
/// the user's file again, keeps every workspace: what the list knew of went
/// with it (it once stayed, and every workspace but the user's own read as
/// taken out).
#[test]
fn a_reverted_switch_list_keeps_every_workspace_after_a_restart() {
    let main = main_cui().clone();
    let names = |cui: &merge::Cui| -> Vec<String> {
        cui.resolved()
            .workspaces
            .iter()
            .map(|w| w.name.clone())
            .collect()
    };
    let all = names(&merge::Cui::new(main.clone(), vec![], CuiFile::default()));
    assert!(all.len() > 2);
    // The user takes the first one out, and keeps a workspace of their own.
    let mut user = CuiFile::default();
    let resolved = merge::Cui::new(main.clone(), vec![], user.clone())
        .resolved()
        .clone();
    edit_workspace::remove_entry(&mut user, &resolved, 0).expect("removed");
    user.workspaces.push(Workspace::named("Mine", "wsMine"));
    // Then puts it back, from Manage customizations.
    let back = merge::Cui::new(main.clone(), vec![], user.clone());
    let removed = changes::changes(&back)
        .into_iter()
        .find(|c| c.kind == changes::Kind::Removed)
        .expect("the removed workspace");
    changes::revert(&mut user, &main, &removed.part);
    assert!(user.workspace_list.is_none() && user.workspace_known.is_empty());
    let again = read(&write(&user)).expect("the user's file");
    let back = names(&merge::Cui::new(main.clone(), vec![], again));
    for name in &all[1..] {
        assert!(back.contains(name), "{name} is gone: {back:?}");
    }
    // Written without a list of its own, the old file still reads whole.
    let mut old = user.clone();
    old.workspace_known = vec!["wsDraftingAnnotation".into(), "wsClassic".into()];
    let again = read(&write(&old)).expect("the user's file");
    let back = names(&merge::Cui::new(main, vec![], again));
    assert!(
        back.iter().any(|n| n == "Drafting & Annotation") && back.iter().any(|n| n == "Classic")
    );
}

/// Manage customizations shows no row for the whole switch list: one for
/// its order and separators, one for each workspace shown or hidden in it,
/// and each goes back alone.
#[test]
fn the_switch_list_changes_show_as_order_and_per_workspace() {
    let main = main_cui().clone();
    let files = main.switch_list();
    let names: Vec<String> = files
        .iter()
        .filter(|e| !e.is_separator())
        .map(|e| e.name.clone())
        .collect();
    let mut list = files.clone();
    list.reverse();
    let hidden = names[0].clone();
    for e in list.iter_mut() {
        if e.name == hidden {
            e.display = false;
        }
    }
    let mut user = CuiFile {
        workspace_list: Some(list),
        ..CuiFile::default()
    };
    let rows = changes::changes(&merge::Cui::new(main.clone(), vec![], user.clone()));
    let parts: Vec<&changes::Part> = rows
        .iter()
        .filter(|c| c.part.category() == changes::Category::Workspaces)
        .map(|c| &c.part)
        .collect();
    let display = changes::Part::Child(
        Box::new(changes::Part::SwitchList),
        format!("display/{}", hidden.to_lowercase()),
    );
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert!(parts.contains(&&changes::Part::SwitchList) && parts.contains(&&display));
    // The order goes back; the workspace stays hidden.
    changes::revert(&mut user, &main, &changes::Part::SwitchList);
    let now = user.workspace_list.clone().expect("still the user's");
    let keys = |l: &[WsListEntry]| l.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    assert_eq!(keys(&now), keys(&files));
    assert!(
        !now.iter()
            .find(|e| e.name == hidden)
            .expect("listed")
            .display
    );
    // Shown again, the list is the files' own: it goes.
    changes::revert(&mut user, &main, &display);
    assert!(user.workspace_list.is_none());
}

/// A partial file's tool whose picture OCS doesn't have shows the picture
/// of OCS's own command that starts the same command; every command of
/// the shipped file with a picture lends it so.
#[test]
fn tool_icon_borrows_the_same_commands_picture() {
    let tool = Tool {
        command: "^C^C_SOLIDEDIT _F _E".into(),
        small: Some(Image::Builtin("RCDATA_16_SOLEDIT_UNKNOWN".into())),
        ..Tool::default()
    };
    assert!(tool_icon(&tool).is_some());
    for command in &main_cui().commands {
        let own = [&command.small, &command.large]
            .into_iter()
            .flatten()
            .find_map(Image::picture);
        if own.is_some() && xml::macro_command(&command.macro_).is_some() {
            assert!(
                command_icon(&command.macro_).is_some(),
                "{}",
                command.macro_
            );
        }
    }
}

/// A partial file gets the keys that are still free; those of the main
/// file and of a file loaded before it stay as they were.
#[test]
fn a_partial_file_takes_no_key_in_use() {
    let key = |key: &str, command: &str| Accelerator {
        key: key.into(),
        command: command.into(),
    };
    let partial = |group: &str, keys: Vec<Accelerator>| CuiFile {
        group: group.into(),
        commands: vec![command_def("go", "Go", "^C^C_line", "Tools")],
        accelerators: keys,
        ..CuiFile::default()
    };
    let mut cui = merge::Cui::shipped();
    let before = cui.resolved().accelerators.clone();
    assert!(before.iter().any(|a| a.key == "Ctrl+C"));
    cui.load_partial(partial(
        "ONE",
        vec![
            key("ctrl + c", "go"),
            key("SHIFT+CTRL+S", "go"),
            key("Ctrl+J", "go"),
        ],
    ));
    cui.load_partial(partial("TWO", vec![key("Ctrl+J", "go")]));
    let now = &cui.resolved().accelerators;
    assert_eq!(now[..before.len()], before[..]);
    assert_eq!(now[before.len()..], [key("Ctrl+J", "ONE:go")]);
}

/// Another panel takes the place on its tab, and folds as the old one did;
/// another command on a button leaves the old label and key tip behind.
#[test]
fn a_replaced_panel_or_command_keeps_its_place() {
    use ribbon::Collapse;
    let mut main = main_cui().clone();
    let tab = main
        .ribbon_tabs
        .iter_mut()
        .find(|tab| tab.panels.len() > 2)
        .expect("a tab with panels");
    let (at, how) = (1, Collapse::Never);
    let old = tab.panels[at].clone();
    tab.set_collapse(&old, how);
    let (tab, main) = (tab.clone(), &main);
    let new = &main
        .ribbon_panels
        .iter()
        .find(|panel| {
            !tab.panels
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&panel.alias))
        })
        .expect("another panel")
        .alias;
    let mut user = CuiFile::default();
    replace::tab_panel(&mut user, main, &tab.alias, at, new).expect("replaced");
    let after = user.ribbon_tab(&tab.alias).expect("changed");
    assert_eq!(
        (after.panels.len(), &after.panels[at]),
        (tab.panels.len(), new)
    );
    assert!(after.collapse.contains(&(new.clone(), how)));

    let old = Tool {
        id: "b1".into(),
        cmd: "line".into(),
        label: "Mine".into(),
        keytip: "L".into(),
        ..Tool::default()
    };
    let new = Tool {
        cmd: "circle".into(),
        ..Tool::default()
    };
    let tool = replace::tool(&old, new);
    assert_eq!(
        (tool.id.as_str(), tool.label.as_str(), tool.keytip.as_str()),
        ("b1", "", "")
    );
}
