use super::*;
use crate::ui::cui::ribbon::SplitDef;

fn icon(name: &str) -> &'static [u8] {
    crate::ui::icons::builtin_icon(name).unwrap_or_else(|| panic!("no icon {name}"))
}

/// The split button of the shipped ribbon with id `id`.
fn shipped_split(id: &str) -> SplitDef {
    fn find(rows: &[PanelRow], id: &str) -> Option<SplitDef> {
        rows.iter()
            .flat_map(|row| &row.items)
            .find_map(|item| match item {
                PanelItem::Split(split) if split.id == id => Some(split.clone()),
                PanelItem::SubPanel(sub) => find(sub, id),
                _ => None,
            })
    }
    main_cui()
        .ribbon_panels
        .iter()
        .find_map(|panel| find(&panel.rows, id))
        .unwrap_or_else(|| panic!("no split button {id}"))
}

/// The Paste list shows its five variants, each with its own picture,
/// which every other place showing the command uses too; the face is
/// plain Paste.
#[test]
fn paste_variants_have_their_own_icons() {
    let commands = [
        "PASTECLIP",
        "PASTEORIG",
        "PASTEBLOCK",
        "PASTEASHYPERLINK",
        "PASTESPEC",
    ];
    let icons: Vec<&[u8]> = commands
        .iter()
        .map(|command| command_icon(command).unwrap_or_else(|| panic!("{command}")))
        .collect();
    for (n, a) in icons.iter().enumerate() {
        for b in &icons[n + 1..] {
            assert_ne!(a, b, "two Paste variants share an icon");
        }
    }
    assert_eq!(
        command_icon("PASTE"),
        Some(icons[0]),
        "the face is plain Paste"
    );
    for command in commands {
        assert!(
            crate::command::all_registered_command_names().contains(&command),
            "{command} runs"
        );
    }
}

/// Authoring Palettes shows its own icon wherever the command appears
/// (ribbon, command search, QAT; the dock tab is tested in `ui::dock`);
/// Tool Palettes and Editor Settings keep the plain tool palette.
#[test]
fn authoring_palettes_have_their_own_icon() {
    let authoring = ocs_commands::icon_assets::AUTHORING_PALETTES;
    for command in ["BAUTHORPALETTE", "BAUTHORPALETTECLOSE"] {
        assert_eq!(command_icon(command), Some(authoring), "{command}");
    }
    let tool_palettes = icon("tool_palettes");
    assert_ne!(authoring, tool_palettes);
    for command in ["TOOLPALETTES", "BESETTINGS"] {
        assert_eq!(command_icon(command), Some(tool_palettes), "{command}");
    }
}

/// The three revision cloud types each show their own icon, in the
/// Revision Cloud list and wherever else the command appears; the list's
/// face shows the Rectangular cloud until another type is chosen.
#[test]
fn revision_cloud_types_have_their_own_icons() {
    let split = shipped_split("REVCLOUD");
    let icons: Vec<&[u8]> = split
        .tools
        .iter()
        .map(|tool| {
            tool.small
                .as_ref()
                .and_then(Image::picture)
                .expect("a picture")
        })
        .collect();
    assert_eq!(icons.len(), 3);
    assert_ne!(icons[0], icons[1]);
    assert_ne!(icons[0], icons[2]);
    assert_ne!(icons[1], icons[2]);
    let face = split
        .image
        .as_ref()
        .and_then(Image::picture)
        .expect("a face");
    assert_eq!(face, icons[0], "the face starts as Rectangular");
    for (tool, icon) in split.tools.iter().zip(&icons) {
        assert_eq!(command_icon(&tool.command), Some(*icon), "{}", tool.command);
    }
}

#[test]
fn command_aliases_and_variants_resolve_target_icons() {
    for (alias, target) in [
        ("RECTANG", "RECT"),
        ("REVCLOUD_RECTANGULAR", "REVCLOUD"),
        ("POLYGON", "POLY"),
        ("ARC", "ARC_3P"),
        ("PASTE", "PASTECLIP"),
        ("CONSTRUCTIONLINE", "XLINE"),
        ("XCLIP", "CLIP"),
        ("LAYER", "LAYERS"),
        ("-LAYER", "LAYERS"),
        ("QLEADER", "LEADER"),
        ("GCCOINCIDENT", "CCONSTRAINT"),
        ("GCEQUAL", "ECONSTRAINT"),
        ("GCVERTICAL", "VCONSTRAINT"),
        ("-BLOCK", "BLOCK"),
        ("-INSERT", "INSERT"),
        ("-LAYOUT", "LAYOUT"),
        ("-DGNIMPORT", "DGNIMPORT"),
        ("-OSNAP", "OSNAP"),
        ("M2P", "MTP"),
        ("QC", "QUICKCALC"),
        ("U", "UNDO"),
        ("MREDO", "REDO"),
        ("QNEW", "NEW"),
        ("QSAVE", "SAVE"),
        ("QUIT", "CLOSE"),
        ("EXIT", "CLOSE"),
        ("SL", "SLICE"),
        ("FLATTEN", "FLATSHOT"),
        ("INF", "INTERFERE"),
        ("BPARAMETER", "PARAMETERS"),
        ("REGEN", "REDRAW"),
        ("LI", "LIST"),
        ("REC", "RECT"),
        ("L", "LINE"),
    ] {
        let alias_icon = command_icon(alias);
        assert!(alias_icon.is_some(), "no icon for {alias}");
        assert_eq!(
            alias_icon,
            command_icon(target),
            "{alias} shares {target}'s icon"
        );
    }
    for command in [
        "UNDO",
        "REDO",
        "NEW",
        "OPEN",
        "SAVE",
        "SAVEAS",
        "CLOSE",
        "HELP",
        "MTP",
        "FROM",
        "QUICKCALC",
        "ORTHO",
        "OSNAP",
        "POLAR",
        "GRID",
        "SNAP",
        "WIPEOUT",
        "NRCONSTRAINT",
        "3DFACE",
        "3DMESH",
        "SLICE",
        "SECTIONPLANE",
        "FLATSHOT",
        "INTERFERE",
        "THICKEN",
        "SOLIDEDIT",
        "3DARRAY",
        "COPYTOLAYER",
        "LAYMCUR",
        "VPLAYER",
        "BACTION",
        "LIST",
        "REDRAW",
        "HIDE",
        "DWGPROPS",
    ] {
        assert!(command_icon(command).is_some(), "no icon for {command}");
    }
    // System variables and SETVAR show the VAR badge.
    let badge = crate::modules::registry::SYSVAR_ICON;
    for sysvar in [
        "SETVAR", "AUPREC", "LUPREC", "PDMODE", "PDSIZE", "ANGDIR", "INSUNITS",
    ] {
        assert_eq!(command_icon(sysvar), Some(badge), "{sysvar}");
    }
}

/// A command's own picture wins over the one a synonym would lend it,
/// and the name a ribbon button gives a command stays.
#[test]
fn own_pictures_win_and_button_names_stay() {
    assert_eq!(command_icon("ARRAY"), Some(icon("array")));
    assert_ne!(command_icon("ARRAY"), command_icon("ARRAYRECT"));
    assert_eq!(ribbon_commands()["COPYBASE"].0, "Copy with Base Point");
    assert_eq!(command_icon("PDFIMPORT"), Some(icon("pdf_import")));
    assert_eq!(ribbon_commands()["PDFIMPORT"].0, "PDF Import");
}

/// The commands the ribbon's tools are named by: their command line, its
/// first word and the tool's own id.
#[test]
fn ribbon_tools_are_found_by_line_word_and_id() {
    let table = ribbon_commands();
    assert_eq!(table["LINE"].0, "Line");
    assert!(table.contains_key("ZOOM EXTENTS"));
    assert!(table.contains_key("ZOOM"));
    assert!(table.contains_key("CREATEPOINTS"));
    // Layout's tools, the side toolbar's, are known too.
    assert_eq!(table["PRINTALL"].0, "Print All");
}

/// The commands of the quad menu's tables all show a picture.
#[test]
fn quad_menu_commands_have_icons() {
    use crate::modules::registry::{quad_no_selection_groups, QUAD_ENTITY_COMMANDS};
    for (type_key, commands) in QUAD_ENTITY_COMMANDS {
        for command in *commands {
            assert!(command_icon(command).is_some(), "{command} ({type_key})");
        }
    }
    for (label, commands) in quad_no_selection_groups() {
        for command in *commands {
            assert!(command_icon(command).is_some(), "{command} ({label})");
        }
    }
    // Was `slide_out_options_show_their_tools_picture`.
    {
        let mut options = 0;
        for panel in &main_cui().ribbon_panels {
            for row in panel.slideout_rows() {
                for item in &row.items {
                    let PanelItem::Split(split) = item else {
                        continue;
                    };
                    let Some(first) = split.tools.first() else {
                        continue;
                    };
                    for tool in &split.tools[1..] {
                        options += 1;
                        assert!(
                            command_icon(tool.command.trim()).is_some(),
                            "{} has no picture (slide-out of {})",
                            tool.command,
                            first.command
                        );
                    }
                }
            }
        }
        assert!(options > 0, "no split tool has options");
    }
}

/// A command of `main.cui` that cancels first names the command it starts;
/// one with more in it names none.
#[test]
fn a_macro_gives_the_command_it_starts() {
    assert_eq!(command_line_of("^C^C_LAYER").as_deref(), Some("LAYER"));
    assert_eq!(
        command_line_of("^C^C_ZOOM EXTENTS").as_deref(),
        Some("ZOOM EXTENTS")
    );
    assert_eq!(command_line_of("^C^C_ZOOM;_E"), None);
    assert_eq!(command_line_of("'_PAN"), None);
    assert_eq!(command_line_of("^C^C_-LAYER"), None);
    assert!(command_icon("REGEN").is_some());
    assert!(
        command_icon("RECTANGLE").is_some(),
        "an alias of the shipped file"
    );
}
