use super::names::{
    cli_command, control_from_name, control_name, is_macro, macro_command, macro_rows,
};
use super::{read, write};
use crate::ui::cui::ribbon::PanelItem;
use crate::ui::cui::{ControlKind, MenuItem, ToolbarItem, ToolbarPos};

#[test]
fn a_macro_types_its_entries() {
    let rows = |m: &str| macro_rows(m).map(|run| (run.cancel, run.rows));
    let of = |cancel: bool, rows: &[&str]| {
        Some((
            cancel,
            rows.iter().map(|r| r.to_string()).collect::<Vec<_>>(),
        ))
    };
    assert_eq!(rows("^C^C_polysolid"), of(true, &["POLYSOLID"]));
    assert_eq!(rows("^c^c_polysolid;_E;^S"), of(true, &["POLYSOLID", "E"]));
    assert_eq!(rows("*^C^C_.LINE"), of(true, &["LINE"]));
    // Words not marked keep their case (a layer's name).
    assert_eq!(rows("^C^C_-layer _m walls"), of(true, &["-LAYER M walls"]));
    assert_eq!(rows("'_color"), of(false, &["'COLOR"]));
    assert_eq!(
        rows("_line;0,0;'_zoom;_e"),
        of(false, &["LINE", "0,0", "'ZOOM", "E"])
    );
    // `\` waits for the user; the end mark after it is no Enter of its own.
    assert_eq!(rows("^C^C_MOVE \\"), of(true, &["MOVE", "\\"]));
    assert_eq!(
        rows("^C^C_LINE;\\;\\;;"),
        of(true, &["LINE", "\\", "\\", ""])
    );
    // Two end marks in a row: Enter alone.
    assert_eq!(
        rows("_CIRCLE;5,5;2;;"),
        of(false, &["CIRCLE", "5,5", "2", ""])
    );
    // A space stays in its entry: the runner reads it as Enter, but not
    // where a command asks for text.
    assert_eq!(
        rows("_TEXT;0,0;2.5;0;Hello there;"),
        of(false, &["TEXT", "0,0", "2.5", "0", "Hello there"])
    );
    // Quoted text and LISP are one entry each.
    assert_eq!(
        rows("^C^C(setq a \"x y\");_TEXT;\"hello world\""),
        of(true, &["(setq a \"x y\")", "TEXT", "\"hello world\""])
    );
    // What cannot run.
    assert_eq!(rows("$M=$(if,$(getvar,tilemode),_MSPACE)"), None);
    assert_eq!(rows("^C^C"), None);

    // A command line is no macro; a macro names the command it starts.
    assert!(!is_macro("CUIUNLOAD my_tools") && !is_macro("ZOOM E"));
    assert!(is_macro("^C^C_LINE") && is_macro("_LINE") && is_macro("LINE;0,0"));
    assert_eq!(macro_command("^c^c_line;0,0").as_deref(), Some("LINE"));
    assert_eq!(macro_command("zoom e").as_deref(), Some("ZOOM"));
    assert_eq!(macro_command("'_zoom").as_deref(), Some("'ZOOM"));
    // The forms other programs write: a dash form, a repeat, a transparent
    // dash form, `^P` in front, and LISP that runs a command.
    assert_eq!(macro_command("^c^c_-hatch").as_deref(), Some("-HATCH"));
    assert_eq!(macro_command("*^C^C_line").as_deref(), Some("LINE"));
    assert_eq!(macro_command("'_-pan;_u").as_deref(), Some("'-PAN"));
    assert_eq!(
        macro_command("^p_arrayedit;_x").as_deref(),
        Some("ARRAYEDIT")
    );
    assert_eq!(
        macro_command("^c^c^P(command \"_draworder\" (ssget) \"\" \"_f\")(princ)^P").as_deref(),
        Some("DRAWORDER")
    );
    assert_eq!(
        macro_command("^c^c^p(ai_other 1 nil)").as_deref(),
        Some("(ai_other 1 nil)")
    );
    // A shipped alias of one of OCS's commands is OCS's.
    assert!(crate::ui::menu_bar::built_in("^c^c_-hatch"));
    assert!(crate::ui::menu_bar::built_in(
        "^c^c^P(command \"_line\" \"0,0\")"
    ));
}

#[test]
fn a_macro_names_its_command() {
    assert_eq!(cli_command("^C^C_ZOOM _E"), "ZOOM");
    assert_eq!(cli_command("^c^c._-view;_seiso"), "VIEW");
    assert_eq!(cli_command("LINE"), "LINE");
    assert_eq!(cli_command(""), "");
    // Was `a_macro_starts_its_command`.
    {
        assert_eq!(crate::ui::ribbon::command_verb("^C^C_LINE 0,0"), "LINE");
        assert_eq!(crate::ui::ribbon::command_verb("^C^C_LINE;\\;\\;;"), "LINE");
        assert_eq!(crate::ui::ribbon::command_verb("'_ZOOM;_E"), "ZOOM");
        assert_eq!(crate::ui::ribbon::command_verb("  circle"), "circle");
        assert_eq!(crate::ui::ribbon::command_verb(""), "");
    }
}

/// A partial file as another CAD program writes it, with parts OCS does
/// not use.
const REFERENCE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<CustSection xml:lang="en-US">
   <FileVersion MajorVersion="0" MinorVersion="6" IncrementalVersion="0" UserVersion="0"/>
   <Header>
      <CommonConfiguration><CommonItems/></CommonConfiguration>
      <WorkspaceRoot>
         <WorkspaceConfigRoot><WorkspaceConfig Display="true"><Name>Mine</Name></WorkspaceConfig></WorkspaceConfigRoot>
         <Workspace UID="wsMine" MenuBar="on" ToolButtonSize="large">
            <Name>Mine</Name>
            <Description>Drawing</Description>
            <WSPopRoot><WSPop Display="1" MenuGroup="ACME" pUID="mnTools"/></WSPopRoot>
            <WSToolbarRoot>
               <WSToolbar Display="1" MenuGroup="ACME" pUID="tbDraw" ToolbarOrient="left" dockrow="0" dockcolumn="0"/>
               <WSToolbar Display="0" MenuGroup="ACME" pUID="tbZoom" ToolbarOrient="top" dockrow="0" dockcolumn="1"/>
            </WSToolbarRoot>
            <WSRibbonRoot><WSRibbonTabSourceReference MenuGroup="ACME" TabId="rtMine"/></WSRibbonRoot>
            <WSESWRoot>
               <WSESW Display="no" ClassName="RIBBON"/>
               <WSESW Display="yes" ClassName="LAYERS" Orientation="left"/>
            </WSESWRoot>
            <WSQuadRoot><WSQuadTab Display="yes" ID="qtMine"/></WSQuadRoot>
         </Workspace>
      </WorkspaceRoot>
   </Header>
   <MenuGroup Name="ACME">
      <MacroGroup Name="Draw">
         <MenuMacro UID="acLine">
            <Macro><Name>Line</Name><Command>^c^c_line</Command><HelpString>Draws lines.</HelpString><Image ID="line_icon"/><CLICommand>LINE</CLICommand></Macro>
         </MenuMacro>
         <MenuMacro UID="acCircle">
            <Macro><Name>Circle</Name><Command>^c^c_circle</Command><Image ID="draw/circle"/></Macro>
         </MenuMacro>
      </MacroGroup>
      <MacroGroup Name="Tools">
         <MenuMacro UID="acLisp">
            <Macro><Name>Lisp</Name><Command>^P(princ)</Command></Macro>
         </MenuMacro>
      </MacroGroup>
      <MenuRoot>
         <AcceleratorRoot>
            <MenuAccelerator><Accelerator><KeyCombo accKeys="Ctrl" AccelChar="L" bUseVirtual="false"/><MenuItem><MacroRef MenuMacroID="acLine"/></MenuItem></Accelerator></MenuAccelerator>
            <MenuAccelerator platform="mac"><Accelerator><KeyCombo accKeys="Alt" AccelChar="L" bUseVirtual="false"/><MenuItem><MacroRef MenuMacroID="acLine"/></MenuItem></Accelerator></MenuAccelerator>
         </AcceleratorRoot>
         <PopMenuRoot>
            <PopMenu UID="mnTools">
               <Alias>POP9</Alias>
               <Name>&amp;Acme</Name>
               <PopMenuItem><NameRef>&amp;Line</NameRef><MenuItem><MacroRef MenuMacroID="acLine"/></MenuItem></PopMenuItem>
               <PopMenuItem IsSeparator="true"/>
               <PopMenuRef pUID="mnMore"><Image ID="more"/></PopMenuRef>
            </PopMenu>
            <PopMenu UID="mnMore">
               <Name>More</Name>
               <PopMenuItem hasDiesel="true"><NameRef>$(if,1,!.)Circle</NameRef><MenuItem><MacroRef MenuMacroID="acCircle"/></MenuItem></PopMenuItem>
            </PopMenu>
            <PopMenu UID="mnUnused"><Alias>POP12</Alias><Name>Unused</Name></PopMenu>
            <PopMenu UID="cmAcmeEdit"><Alias>CMEDIT</Alias><Name>Edit</Name>
               <PopMenuItem><NameRef>Lisp</NameRef><MenuItem><MacroRef MenuMacroID="acLisp"/></MenuItem></PopMenuItem>
            </PopMenu>
         </PopMenuRoot>
         <ToolbarRoot>
            <Toolbar ToolbarOrient="left" ToolbarVisible="show" rows="1" UID="tbDraw" xval="0" yval="0">
               <Alias>TB_Draw</Alias>
               <Name>Acme Draw</Name>
               <ToolbarButton><Name>Line</Name><MenuItem><MacroRef MenuMacroID="acLine"/></MenuItem></ToolbarButton>
               <ToolbarFlyout UseOwnIcon="false" pTargetAlias="TB_Zoom"><FlyoutName>Zoom</FlyoutName><Image ID="zoom"/></ToolbarFlyout>
               <ToolbarButton IsSeparator="true"/>
               <ToolbarControl Control="LayerControl" Width="180"/>
               <ToolbarControl Control="PerspectiveControl"/>
            </Toolbar>
            <Toolbar ToolbarOrient="top" ToolbarVisible="hide" rows="1" UID="tbZoom" xval="0" yval="0">
               <Alias>TB_Zoom</Alias>
               <Name>Zoom</Name>
               <ToolbarButton><Name>Circle</Name><MenuItem><MacroRef MenuMacroID="acCircle"/></MenuItem></ToolbarButton>
            </Toolbar>
         </ToolbarRoot>
         <DoubleClickRoot><DoubleClickAction UID="dcLine"><Name>Line</Name></DoubleClickAction></DoubleClickRoot>
         <RibbonRoot>
            <RibbonPanelSourceCollection>
               <RibbonPanelSource UID="rpMine" Text="Mine" KeyTip="M">
                  <Name>My Panel</Name>
                  <RibbonRow>
                     <RibbonSplitButton ButtonStyle="LargeWithText" Behavior="SplitFollow">
                        <RibbonCommandButton MenuMacroID="acLine"/>
                        <RibbonSeparator SeparatorStyle="Line"/>
                        <RibbonCommandButton MenuMacroID="acCircle" Text="Round"/>
                     </RibbonSplitButton>
                     <RibbonRowPanel TopJustify="false">
                        <RibbonRow><RibbonCommandButton MenuMacroID="acCircle" ButtonStyle="SmallWithText"/></RibbonRow>
                     </RibbonRowPanel>
                     <RibbonToggleButton MenuMacroID="acLisp" Text="Toggle"/>
                     <RibbonControl Id="LayerStateControl" Text="Layer State"/>
                  </RibbonRow>
                  <RibbonPanelBreak/>
                  <RibbonRow><RibbonControl Id="TextStyleControl" Text="Text Style"/></RibbonRow>
               </RibbonPanelSource>
            </RibbonPanelSourceCollection>
            <RibbonTabSourceCollection>
               <RibbonTabSource UID="rtMine" Text="Acme"><Name>Acme Tab</Name><RibbonPanelSourceReference PanelId="rpMine" ResizeStyle="NoCollapse"/></RibbonTabSource>
            </RibbonTabSourceCollection>
            <RibbonTabSelectors><RibbonTabSelector Rule="OnArrayCreate" Tabs="rtMine"/></RibbonTabSelectors>
         </RibbonRoot>
         <QuadRoot><QuadTab UID="qtMine"/></QuadRoot>
      </MenuRoot>
   </MenuGroup>
</CustSection>
"#;

/// A tab's text on the ribbon and its title in the tree are both kept;
/// a missing one is the other.
#[test]
fn a_tab_keeps_its_label_and_its_title() {
    let file = read(REFERENCE).expect("reads");
    let tab = &file.ribbon_tabs[0];
    assert_eq!((tab.title.as_str(), tab.tree_title()), ("Acme", "Acme Tab"));
    let back = read(&write(&file)).expect("reads back");
    assert_eq!(back.ribbon_tabs[0].tree_title(), "Acme Tab");
    assert_eq!(back.ribbon_tabs[0].title, "Acme");
    let mut same = file.clone();
    same.ribbon_tabs[0].tree_name.clear();
    let back = read(&write(&same)).expect("reads back");
    assert_eq!(back.ribbon_tabs[0].tree_title(), "Acme");
    assert!(back.ribbon_tabs[0].tree_name.is_empty());
}

/// A toggle button keeps its state, in a row and in a split button's
/// list, and is written back as a toggle.
#[test]
fn a_toggle_button_keeps_its_state() {
    let text = REFERENCE.replace(
        r#"<RibbonRow><RibbonControl Id="TextStyleControl" Text="Text Style"/></RibbonRow>"#,
        r#"<RibbonRow><RibbonControl Id="TextStyleControl" Text="Text Style"/></RibbonRow>
           <RibbonRow>
             <RibbonToggleButton MenuMacroID="acLine" Text="Grid" ButtonStyle="SmallWithText" KeyTip="G"><State>$(if,$(getvar,GRIDMODE),!.)</State></RibbonToggleButton>
             <RibbonSplitButton ButtonStyle="LargeWithText" Behavior="SplitFollow">
               <RibbonToggleButton MenuMacroID="acCircle"><State>$(if,$(getvar,ORTHOMODE),!.)</State></RibbonToggleButton>
             </RibbonSplitButton>
           </RibbonRow>"#,
    );
    assert_ne!(text, REFERENCE, "the sample row is there");
    let toggles = |file: &crate::ui::cui::CuiFile| -> Vec<String> {
        let mut out = Vec::new();
        crate::ui::cui::command::for_each_tool(&mut file.clone(), &mut |tool| {
            out.extend(tool.toggle.clone());
        });
        out
    };
    let file = read(&text).expect("reads");
    let found = toggles(&file);
    // The sample's own toggle has no state.
    assert_eq!(
        found,
        [
            "",
            "$(if,$(getvar,GRIDMODE),!.)",
            "$(if,$(getvar,ORTHOMODE),!.)"
        ]
    );
    let written = write(&file);
    assert_eq!(written.matches("<RibbonToggleButton").count(), 3);
    assert_eq!(toggles(&read(&written).expect("reads back")), found);
}

/// How a panel collapses on a tab is read, and written back only when it
/// is not the default.
#[test]
fn a_panel_keeps_how_it_collapses_on_its_tab() {
    use crate::ui::cui::ribbon::Collapse;
    let mut file = read(REFERENCE).expect("reads");
    assert_eq!(file.ribbon_tabs[0].collapse_of("rpMine"), Collapse::Never);
    let back = read(&write(&file)).expect("reads back");
    assert_eq!(back.ribbon_tabs[0].collapse_of("rpMine"), Collapse::Never);
    file.ribbon_tabs[0].set_collapse("rpMine", Collapse::Last);
    assert!(write(&file).contains(r#"ResizeStyle="CollapseLast""#));
    file.ribbon_tabs[0].set_collapse("rpMine", Collapse::Auto);
    assert!(!write(&file).contains("ResizeStyle"));
}

#[test]
fn a_reference_file_reads_into_the_model() {
    let file = read(REFERENCE).expect("reads");
    assert_eq!(file.group, "ACME");
    let groups: Vec<&str> = file.commands.iter().map(|c| c.group.as_str()).collect();
    assert_eq!(groups, ["Draw", "Draw", "Tools"]);
    let line = file.command("acLine").expect("the line command");
    assert_eq!(line.macro_, "^c^c_line");
    assert_eq!(line.help, "Draws lines.");

    // The menu bar holds what the workspace lists; a submenu sits in its
    // menu; a menu nothing shows is kept as it is.
    assert_eq!(file.menus.len(), 1);
    let tools = &file.menus[0];
    assert_eq!(
        (tools.alias.as_str(), tools.title.as_str()),
        ("mnTools", "&Acme")
    );
    let MenuItem::Item(item) = &tools.items[0] else {
        panic!("an item")
    };
    assert_eq!(
        (item.cmd.as_str(), item.label.as_str()),
        ("acLine", "&Line")
    );
    // Its key is the command's, for every platform; the Mac's is kept.
    assert_eq!(file.keys_of("acLine"), ["Ctrl+L"]);
    assert!(file
        .extra
        .iter()
        .any(|raw| raw.contains("platform=\"mac\"")));
    assert!(matches!(&tools.items[2], MenuItem::Sub(sub) if sub.alias == "mnMore"));
    assert!(file.extra.iter().any(|raw| raw.contains("mnUnused")));
    // The right-click menu goes by its fixed alias.
    assert!(file.shortcut_menu("CMEDIT").is_some());

    // Toolbars go by their alias; the flyout finds its toolbar by it.
    let draw = file.toolbar("TB_Draw").expect("the draw toolbar");
    assert_eq!(draw.title, "Acme Draw");
    assert_eq!(draw.pos, ToolbarPos::Left);
    let ToolbarItem::Tool(button) = &draw.items[0] else {
        panic!("a button")
    };
    assert!(
        button.label.is_empty(),
        "the command's own name is no label"
    );
    assert!(
        matches!(&draw.items[1], ToolbarItem::Flyout(f) if f.target == "TB_Zoom" && f.own_icon.is_none())
    );
    assert_eq!(
        draw.items[3],
        ToolbarItem::Control(ControlKind::Layer, Some(180))
    );
    // Its width is written back.
    assert!(super::write(&file).contains(r#"<ToolbarControl Control="LayerControl" Width="180"/>"#));
    assert!(matches!(&draw.items[4], ToolbarItem::Kept(raw) if raw.contains("PerspectiveControl")));
    assert!(!file.toolbar("TB_Zoom").expect("zoom").display);

    // The workspace: its toolbar by alias, only those it shows, the ribbon
    // hidden, its other panels kept.
    let workspace = &file.workspaces[0];
    assert_eq!(workspace.name, "Mine");
    assert_eq!(workspace.menubar, crate::ui::cui::Tristate::On);
    assert_eq!(workspace.ribbon, crate::ui::cui::Tristate::Off);
    let shown: Vec<&str> = workspace
        .toolbars
        .iter()
        .filter(|t| t.display)
        .map(|t| t.alias.as_str())
        .collect();
    assert_eq!(shown, ["TB_Draw"]);
    assert_eq!(
        workspace.ribbon_tabs,
        Some(vec![crate::ui::cui::WsRef::new("rtMine")])
    );
    assert_eq!(workspace.panels.len(), 1);
    assert!(workspace.extra.iter().any(|raw| raw.contains("WSQuadRoot")));

    // The panel: a split button with a line, a sub-panel, and what OCS
    // lacks kept in its place; the slideout after the break.
    let panel = file.ribbon_panel("rpMine").expect("the panel");
    assert_eq!((panel.title.as_str(), panel.keytip.as_str()), ("Mine", "M"));
    assert_eq!(panel.slideout_from, Some(1));
    let row = &panel.rows[0].items;
    assert!(
        matches!(&row[0], PanelItem::Split(s) if s.tools.len() == 2 && s.breaks == [1] && s.tools[1].label == "Round")
    );
    assert!(matches!(&row[1], PanelItem::SubPanel(rows) if rows.len() == 1 && !rows.top_justify));
    assert!(write(&file).contains(r#"<RibbonRowPanel TopJustify="false">"#));
    // A toggle button without a state: a toggle that is never on.
    assert!(
        matches!(&row[2], PanelItem::Button { tool, .. } if tool.toggle.as_deref() == Some(""))
    );
    assert!(matches!(&row[3], PanelItem::Kept(raw) if raw.contains("LayerStateControl")));
    assert_eq!(
        file.ribbon_tab("rtMine").map(|t| t.title.as_str()),
        Some("Acme")
    );
}

/// Saved unchanged, everything OCS does not use is still in the file, and
/// it reads back the same.
#[test]
fn a_reference_file_keeps_what_ocs_does_not_use() {
    let file = read(REFERENCE).expect("reads");
    let saved = write(&file);
    for part in [
        "<CommonConfiguration>",
        "<DoubleClickRoot>",
        "<QuadRoot>",
        "<RibbonTabSelectors>",
        "<WSQuadRoot>",
        "ClassName=\"LAYERS\"",
        "UID=\"mnUnused\"",
        "PerspectiveControl",
        "RibbonToggleButton",
        "LayerStateControl",
        "platform=\"mac\"",
        "<Description>Drawing</Description>",
    ] {
        assert!(saved.contains(part), "{part} lost:\n{saved}");
    }
    // The kept parts go back to their root, the roots in a fixed order.
    let sorted = |mut f: crate::ui::cui::CuiFile| {
        f.extra.sort();
        f
    };
    let back = read(&saved).expect("reads back");
    assert_eq!(sorted(back.clone()), sorted(file));
    assert_eq!(write(&back), saved);
}

/// The values files of other programs use that OCS's own does not: buttons
/// that open their list, an unknown style, a dialog launcher, version
/// stamps, `Show` for `Display`. None refuses the file, and it reads back
/// the same.
#[test]
fn a_file_with_values_of_other_programs_reads() {
    use crate::ui::cui::ribbon::{ButtonStyle, SplitBehavior};
    let swap = |text: String, from: &str, to: &str| {
        assert!(text.contains(from), "{from} is in the sample");
        text.replace(from, to)
    };
    let text = swap(
        REFERENCE.to_string(),
        r#"Behavior="SplitFollow">"#,
        r#"Behavior="DropDownNoFollow"><ModifiedRev MajorVersion="18"/>"#,
    );
    let text = swap(text, r#"TopJustify="false""#, r#"TopJustify="False""#);
    let text = swap(text, r#""SmallWithText""#, r#""Enormous""#);
    let text = swap(
        text,
        "<RibbonPanelBreak/>",
        r#"<RibbonPanelBreak/><ModifiedRev MajorVersion="18"/>
           <DialogBoxLauncher UID="dl" CommandID="ACLINE" CommandType="Macro" KeyTip="LN"/>"#,
    );
    let text = swap(
        text,
        r#"TabId="rtMine"/>"#,
        r#"TabId="rtMine" Show="false"/>"#,
    );
    let text = swap(
        text,
        "<Name>More</Name>",
        r#"<Name>More</Name><Description>About it</Description><ModifiedRev MajorVersion="18"/>"#,
    );
    let file = read(&text).expect("reads");
    let panel = &file.ribbon_panels[0];
    assert_eq!(panel.launcher.as_deref(), Some("^c^c_line"));
    assert_eq!(panel.launcher_keytip, "LN");
    let PanelItem::Split(split) = &panel.rows[0].items[0] else {
        panic!("a split button: {:?}", panel.rows[0].items[0]);
    };
    assert_eq!(split.behavior, SplitBehavior::DropDown);
    let PanelItem::SubPanel(sub) = &panel.rows[0].items[1] else {
        panic!("a sub-panel: {:?}", panel.rows[0].items[1]);
    };
    assert!(!sub.top_justify);
    assert!(matches!(
        &sub.rows[0].items[0],
        PanelItem::Button {
            style: ButtonStyle::SmallWithText,
            ..
        }
    ));
    let tabs = file.workspaces[0].ribbon_tabs.as_ref().expect("tabs");
    assert!(!tabs[0].display);
    let saved = write(&file);
    assert!(!saved.contains("ModifiedRev"));
    assert!(saved.contains("About it"));
    let sorted = |mut f: crate::ui::cui::CuiFile| {
        f.extra.sort();
        f
    };
    assert_eq!(
        sorted(read(&saved).expect("reads back")),
        sorted(file.clone())
    );
}

/// A command a file calls something else runs, and shows the picture of,
/// OCS's own; one OCS lacks stays as it is. Only the macro read changes:
/// the file keeps its own.
#[test]
fn commands_under_other_names_are_ocss_own() {
    let line = |text: &str| crate::ui::cui::xml::macro_as_line(text).unwrap_or_default();
    assert_eq!(line("^C^C_AeccCreateCorridor "), "CREATECORRIDOR");
    assert_eq!(line("^C^C_AeccAddRail"), "AECCADDRAIL");
    assert_eq!(line("^C^C_AeccSmoothSurface"), "SURFACESMOOTH");
    assert_eq!(line("^C^C^P_ai_draworder _Front ^P "), "DRAWORDER_FRONT");
    assert_eq!(line("^C^C(ai_tiledvp 3 \"_R\") "), "VPORTS 3R");
    assert_eq!(line("'_3DFOrbit"), "'3DORBIT");
    assert_eq!(line("^C^C_mredo 1 "), "REDO");
}

/// A macro behind a test names the command it runs, the one that opens
/// rather than the one that closes.
#[test]
fn a_macro_behind_a_test_names_its_command() {
    use crate::ui::cui::xml::macro_command;
    let command = |text: &str| macro_command(text).unwrap_or_default();
    assert_eq!(
        command("$M=$(if,$(eq,$(substr,$(getvar,cmdnames),1,4),GRIP),_move,^C^C_move) "),
        "MOVE"
    );
    assert_eq!(
        command("$M=$(if,$(and,$(>,$(getvar,opmstate),0)),^C^C_propertiesclose,^C^C_properties) "),
        "PROPERTIES"
    );
    assert_eq!(
        command("$M=$(if,$(eq,$(getvar,qcstate),0),'_quickcalc,'_qcclose)"),
        "'QUICKCALC"
    );
}

/// Lists and toggle buttons other programs name in their own way are the
/// ones OCS has; every command named for a toggle comes with OCS.
#[test]
fn lists_and_toggles_under_other_names_are_ocss_own() {
    for (id, command) in super::names::TOGGLES {
        assert!(
            crate::ui::cui::main_cui().command(command).is_some(),
            "{id}: no command {command}"
        );
    }
    for (id, _, commands) in super::names::OPTION_LISTS {
        for command in *commands {
            assert!(
                crate::ui::cui::main_cui().command(command).is_some(),
                "{id}: no command {command}"
            );
        }
    }
    let text = REFERENCE.replace(
        r#"<RibbonControl Id="TextStyleControl" Text="Text Style"/>"#,
        r#"<RibbonGalleryControl Id="AcTextStyleCombo" Text="Styles"/>
           <RibbonToggleButton Id="AcLayerCommandToggleButton" Text="Layers"/>
           <RibbonToggleButton Id="AeccLayerCommandToggleButton" Text="Layers"/>
           <RibbonToggleButton Id="SomethingElse" Text="Other"/>"#,
    );
    let file = read(&text).expect("reads");
    let row = &file.ribbon_panels[0].rows[1].items;
    assert!(matches!(
        &row[0],
        PanelItem::Control {
            kind: ControlKind::TextStyle,
            ..
        }
    ));
    for item in &row[1..=2] {
        assert!(matches!(
            item,
            PanelItem::Button { tool, .. } if tool.cmd == "layers_2" && tool.toggle.is_none()
        ));
    }
    assert!(matches!(&row[3], PanelItem::Kept(_)));
}

/// The reference program's own default file, when one is at hand: it
/// reads, and saving it loses nothing OCS reads. Run by hand with
/// `OCS_REFERENCE_CUI` set to its path.
#[test]
#[ignore]
fn the_reference_programs_default_file_loads() {
    let Ok(path) = std::env::var("OCS_REFERENCE_CUI") else {
        return;
    };
    let text = std::fs::read_to_string(path).expect("the file");
    let mut file = read(&text).expect("reads");
    let mut back = read(&write(&file)).expect("reads back");
    back.extra.sort();
    file.extra.sort();
    assert_eq!(back, file);
}

/// A command typed by a name of its own keeps it through a write and a
/// read; one typed as the command its macro starts keeps none.
#[test]
fn a_typed_name_reads_back() {
    use crate::ui::cui::command::{user_commands, CommandDef};
    use crate::ui::cui::{CuiFile, Image};
    let file = CuiFile {
        group: "USER".into(),
        commands: vec![
            CommandDef {
                id: "mark".into(),
                name: "Mark".into(),
                macro_: "^C^C_CIRCLE;5,5;2;".into(),
                cli: "MARK".into(),
                small: Some(Image::File("pic.svg".into())),
                ..CommandDef::default()
            },
            CommandDef {
                id: "line".into(),
                name: "Line".into(),
                macro_: "^C^C_LINE".into(),
                ..CommandDef::default()
            },
        ],
        ..CuiFile::default()
    };
    let text = write(&file);
    assert!(text.contains("<CLICommand>MARK</CLICommand>"), "{text}");
    assert!(text.contains("<CLICommand>LINE</CLICommand>"), "{text}");
    let back = read(&text).expect("reads");
    assert_eq!(back.command("mark").map(|c| c.cli.as_str()), Some("MARK"));
    assert_eq!(back.command("line").map(|c| c.cli.as_str()), Some(""));

    // The command line knows the first by its name, with its macro's
    // lines and its picture; the second is no command of the user's.
    let mine = user_commands(&back);
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].name, "MARK");
    assert_eq!(mine[0].sequence, "_CIRCLE;5,5;2;");
    assert_eq!(mine[0].icon.as_deref(), Some("pic.svg"));
}

/// A toolbox without tools, and the order of the tools in one, survive a
/// save; the user's order of commands of the files below, a rename and a
/// removal are kept too.
#[test]
fn toolboxes_round_trip_with_their_order() {
    use crate::ui::cui::command::CommandDef;
    use crate::ui::cui::{CuiFile, Toolbox};
    let command = |id: &str, group: &str| CommandDef {
        id: id.into(),
        name: id.into(),
        macro_: format!("^C^C_{id}"),
        group: group.into(),
        ..CommandDef::default()
    };
    let file = CuiFile {
        group: "OCS".into(),
        commands: vec![command("a", "Draw"), command("b", "Draw"), command("c", "")],
        toolboxes: vec![
            Toolbox {
                name: "Draw".into(),
                order: vec!["b".into(), "a".into()],
                ..Toolbox::default()
            },
            Toolbox {
                name: "Empty".into(),
                ..Toolbox::default()
            },
            Toolbox {
                name: "Mine".into(),
                order: vec!["line".into(), "circle".into()],
                was: "Theirs".into(),
                ..Toolbox::default()
            },
            Toolbox {
                name: "Gone".into(),
                deleted: true,
                ..Toolbox::default()
            },
        ],
        ..CuiFile::default()
    };
    let back = read(&write(&file)).expect("reads back");
    let ids = |name: &str| -> Vec<String> {
        back.toolbox_tools(name)
            .iter()
            .map(|c| c.id.clone())
            .collect()
    };
    assert_eq!(ids("Draw"), ["b", "a"]);
    assert_eq!(back.toolbox_names(), ["Draw", "Empty", "Mine", ""]);
    let mine = back.toolbox("Mine").expect("kept");
    assert_eq!(mine.order, ["line", "circle"]);
    assert_eq!(mine.was, "Theirs");
    assert!(back.toolbox("Gone").expect("kept").deleted);
    assert_eq!(ids(""), ["c"]);
}

/// A shipped menu the user deleted is written to say so, and read back.
#[test]
fn a_deleted_menu_is_kept_in_the_file() {
    let file = crate::ui::cui::CuiFile {
        menus: vec![crate::ui::cui::Menu {
            alias: "mnFile".into(),
            title: "&File".into(),
            deleted: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let back = read(&write(&file)).expect("reads back");
    assert!(back.menu("mnFile").expect("kept").deleted);
}

/// A right-click menu with an ID of its own keeps every alias, a typed one
/// too; one with only a typed alias is still a right-click menu.
#[test]
fn a_menus_aliases_round_trip() {
    use crate::ui::cui::Menu;
    let file = crate::ui::cui::CuiFile {
        shortcut_menus: vec![
            Menu {
                alias: "cmMine".into(),
                title: "Mine".into(),
                aliases: vec!["CMEDIT".into(), "GRIPS".into(), "mine".into()],
                ..Default::default()
            },
            Menu {
                alias: "cmTyped".into(),
                title: "Typed".into(),
                aliases: vec!["typed".into()],
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let back = read(&write(&file)).expect("reads back");
    assert_eq!(back.shortcut_menus, file.shortcut_menus);
    assert!(back.menus.is_empty());
    assert_eq!(back.shortcut_menus_for("GRIPS").len(), 1);
}

/// The contextual tab rules, the text editor's and the other new
/// controls and a ribbon button's KeyTip read and write back; a rule OCS
/// does not know stays as the file names it.
#[test]
fn tab_rules_controls_and_button_key_tips_read_back() {
    use crate::ui::cui::ribbon::ContextRule;
    let file = read(REFERENCE).expect("reads");
    assert_eq!(
        file.tab_rules[0].rule,
        ContextRule::Other("OnArrayCreate".into())
    );
    assert_eq!(file.tab_rules[0].tabs, ["rtMine"]);
    let mut file = file;
    file.tab_rules.push(crate::ui::cui::ribbon::TabRule {
        rule: ContextRule::TextEdit,
        tabs: vec!["rtMine".into(), "rtMore".into()],
    });
    let panel = &mut file.ribbon_panels[0];
    for kind in [
        ControlKind::TextStyleGallery,
        ControlKind::TextFormatLists,
        ControlKind::VisibilityState,
        ControlKind::XrefFade,
    ] {
        panel.rows[1].items.push(PanelItem::control(kind));
    }
    let PanelItem::Split(split) = &mut panel.rows[0].items[0] else {
        panic!("a split button")
    };
    split.tools[0].keytip = "LI".into();
    let saved = write(&file);
    assert!(
        saved.contains(r#"Rule="OnTextEdit" Tabs="rtMine,rtMore""#),
        "{saved}"
    );
    let back = read(&saved).expect("reads back");
    assert_eq!(back.tab_rules, file.tab_rules);
    assert_eq!(back.ribbon_panels[0].rows[1], file.ribbon_panels[0].rows[1]);
    let PanelItem::Split(split) = &back.ribbon_panels[0].rows[0].items[0] else {
        panic!("a split button")
    };
    assert_eq!(split.tools[0].keytip, "LI");
    // Was `control_names_read_back`.
    {
        for kind in ControlKind::ALL {
            assert_eq!(control_from_name(control_name(kind)), Some(kind));
        }
        assert_eq!(control_from_name("layercontrol"), Some(ControlKind::Layer));
        assert_eq!(control_from_name("LayerStateControl"), None);
    }
    // Was `a_split_button_keeps_its_key_tip`.
    {
        use crate::ui::cui::ribbon::{PanelItem, SplitDef};
        let mut file = read(REFERENCE).expect("reads");
        file.ribbon_panels[0].rows[0]
            .items
            .push(PanelItem::Split(SplitDef {
                id: "my-split".into(),
                keytip: "SP".into(),
                ..SplitDef::default()
            }));
        let back = read(&write(&file)).expect("reads back");
        let split = back.ribbon_panels[0].rows[0]
            .items
            .iter()
            .find_map(|item| match item {
                PanelItem::Split(split) if split.id == "my-split" => Some(split),
                _ => None,
            });
        assert_eq!(split.map(|s| s.keytip.as_str()), Some("SP"));
    }
}

/// A workspace's ribbon tab names the panels it hides; they read back.
#[test]
fn a_workspace_tab_keeps_its_hidden_panels() {
    use crate::ui::cui::{CuiFile, Workspace, WsRef};
    let mut tab = WsRef::new("rtDraw");
    tab.panels.push(WsRef {
        display: false,
        ..WsRef::new("rpDrawModify")
    });
    let mut hidden = WsRef::new("rtManage");
    hidden.display = false;
    let file = CuiFile {
        group: "T".into(),
        workspaces: vec![Workspace {
            ribbon_tabs: Some(vec![tab, hidden]),
            panels: vec![crate::ui::cui::WsPanel {
                id: "LAYERS".into(),
                float_x: Some(300.6),
                ..Default::default()
            }],
            ..Workspace::named("Mine", "wsMine")
        }],
        ..CuiFile::default()
    };
    let text = super::write(&file);
    // Positions are written in whole pixels.
    assert!(text.contains(r#"xval="301""#), "{text}");
    let back = super::read(&text).unwrap();
    assert_eq!(
        back.workspaces[0].ribbon_tabs,
        file.workspaces[0].ribbon_tabs
    );
    assert_eq!(super::write(&back), text);
}
