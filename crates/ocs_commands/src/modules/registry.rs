// The tables the program reads about its commands and system variables. The
// ribbon tabs that come with OCS are in the shipped customization file
// (`assets/cui/main.cui`).

/// Dedicated `VAR` badge SVG for system variables and `SETVAR`.
pub static SYSVAR_ICON: &[u8] = include_bytes!("../../../../assets/icons/sysvar.svg");

/// Names of system variables, which the application registers here (its
/// SETVAR tables, and each module that answers a variable of its own) so
/// HELP and the `VAR` badge know them without a second list.
pub struct VariableNames(pub fn() -> Vec<&'static str>);
inventory::collect!(VariableNames);

/// Every system variable the registry knows: the header variables and the
/// ones the application registers (`VariableNames`): its SETVAR tables and
/// the modules that answer a variable of their own.
pub fn system_variables() -> impl Iterator<Item = &'static str> {
    crate::entities::header_vars::HEADER_VARS
        .iter()
        .map(|var| var.name)
        .chain(
            inventory::iter::<VariableNames>
                .into_iter()
                .flat_map(|source| (source.0)()),
        )
}

/// Whether `name` is a registered system variable (HELP opens its own page).
pub fn is_system_variable(name: &str) -> bool {
    system_variables().any(|sysvar| sysvar.eq_ignore_ascii_case(name))
}

/// Applicable-command side table for the quad cursor menu
/// (docs/quad-menu.md §3.3): canonical `entity_type_name()` keys
/// (src/entities/traits.rs:174) mapped to 6–12 existing OCS commands, generic
/// modify first, then the type-specific edits. Labels and icons resolve
/// through the command table (`ocs_ui::ui::command_table`).
pub static QUAD_ENTITY_COMMANDS: &[(&str, &[&str])] = &[
    (
        "Line",
        &[
            "MOVE",
            "COPY",
            "ROTATE",
            "SCALE",
            "ARRAYRECT",
            "FILLET",
            "CHAMFER",
            "TRIM",
            "EXTEND",
            "LENGTHEN",
            "BREAK",
            "ERASE",
        ],
    ),
    (
        "CenterMark",
        &["MOVE", "COPY", "ROTATE", "SCALE", "MIRROR", "ERASE"],
    ),
    (
        "CenterLine",
        &["MOVE", "COPY", "ROTATE", "SCALE", "MIRROR", "ERASE"],
    ),
    (
        "LwPolyline",
        &[
            "MOVE", "COPY", "ROTATE", "SCALE", "MIRROR", "PEDIT", "OFFSET", "EXPLODE", "ERASE",
        ],
    ),
    (
        "Revcloud",
        &[
            "MOVE",
            "COPY",
            "ROTATE",
            "SCALE",
            "REVCLOUD_RECTANGULAR",
            "REVCLOUD_POLYGONAL",
            "ERASE",
        ],
    ),
    (
        "Circle",
        &[
            "MOVE", "COPY", "ROTATE", "SCALE", "MIRROR", "OFFSET", "ERASE",
        ],
    ),
    (
        "Arc",
        &[
            "MOVE",
            "COPY",
            "ROTATE",
            "SCALE",
            "MIRROR",
            "OFFSET",
            "LENGTHEN",
            "DIMRADIUS",
            "ERASE",
        ],
    ),
    (
        "Ellipse",
        &[
            "MOVE",
            "COPY",
            "ROTATE",
            "SCALE",
            "MIRROR",
            "ARRAYRECT",
            "OFFSET",
            "ERASE",
        ],
    ),
    (
        "Spline",
        &[
            "MOVE",
            "COPY",
            "ROTATE",
            "SCALE",
            "MIRROR",
            "SPLINEDIT",
            "LENGTHEN",
            "ERASE",
        ],
    ),
    (
        "Point",
        &[
            "MOVE",
            "COPY",
            "ROTATE",
            "SCALE",
            "MATCHPROP",
            "LIST",
            "ERASE",
        ],
    ),
    (
        "MText",
        &[
            "MOVE",
            "COPY",
            "ROTATE",
            "SCALE",
            "ARRAYRECT",
            "TEXTEDIT",
            "MTEDIT",
            "TXT2MTXT",
            "ERASE",
        ],
    ),
    (
        "Text",
        &[
            "MOVE", "COPY", "ROTATE", "SCALE", "MIRROR", "TEXTEDIT", "TXT2MTXT", "ERASE",
        ],
    ),
    (
        "Dimension",
        &[
            "MOVE",
            "COPY",
            "ROTATE",
            "SCALE",
            "MIRROR",
            "DIMEDIT",
            "DIMTEDIT",
            "DIMSPACE",
            "DIMOVERRIDE",
            "DIMBREAK",
            "DIMCENTER",
            "ERASE",
        ],
    ),
    (
        "Hatch",
        &[
            "MOVE",
            "COPY",
            "ROTATE",
            "SCALE",
            "MIRROR",
            "OFFSET",
            "HATCHEDIT",
            "MATCHPROP",
            "ERASE",
        ],
    ),
    (
        "Insert",
        &[
            "MOVE",
            "COPY",
            "ROTATE",
            "SCALE",
            "MIRROR",
            "ARRAYRECT",
            "EXPLODE",
            "CLIP",
            "BEDIT",
            "REFEDIT",
            "RESETBLOCK",
            "ERASE",
        ],
    ),
    (
        "MultiLeader",
        &[
            "MOVE", "COPY", "ROTATE", "SCALE", "MIRROR", "EXPLODE", "ERASE",
        ],
    ),
    (
        "Leader",
        &[
            "MOVE", "COPY", "ROTATE", "SCALE", "MIRROR", "LEADER", "EXPLODE", "ERASE",
        ],
    ),
    (
        "Table",
        &[
            "MOVE", "COPY", "ROTATE", "SCALE", "TABLEDIT", "EXPLODE", "ERASE",
        ],
    ),
    (
        "Viewport",
        &["MOVE", "COPY", "SCALE", "VPLAYER", "VPCLIP", "ERASE"],
    ),
    (
        "Solid",
        &[
            "MOVE",
            "COPY",
            "ROTATE",
            "SCALE",
            "MIRROR",
            "ARRAYRECT",
            "EXPLODE",
            "ERASE",
        ],
    ),
];

/// The applicable commands of one entity type key: exact canonical
/// (`entity_type_name()`) match first, then a case-insensitive fallback, so
/// plugins using their own `class_id` casing still resolve. Unknown keys give
/// an empty slice.
pub fn quad_entity_commands(type_key: &str) -> &'static [&'static str] {
    if let Some((_, cmds)) = QUAD_ENTITY_COMMANDS
        .iter()
        .find(|(key, _)| *key == type_key)
    {
        return cmds;
    }
    QUAD_ENTITY_COMMANDS
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(type_key))
        .map_or(&[], |(_, cmds)| cmds)
}

/// Creation commands the No Selection quad offers as tabs, grouped under
/// short labels (docs/quad-menu.md §1, "No Selection Quad" row). Every
/// command resolves a ribbon icon exactly like the ribbon itself.
pub static QUAD_NO_SELECTION_COMMAND_GROUPS: &[(&str, &[&str])] = &[
    (
        "Draw",
        &[
            "LINE", "CIRCLE", "ARC", "ELLIPSE", "RECT", "PLINE", "SPLINE", "POINT", "HATCH",
            "REVCLOUD",
        ],
    ),
    (
        "Dimension",
        &[
            "DIMLINEAR",
            "DIMALIGNED",
            "DIMRADIUS",
            "DIMDIAMETER",
            "DIMANGULAR",
            "DIMJOGGED",
            "DIMCENTER",
        ],
    ),
    (
        "Annotate",
        &["TEXT", "MTEXT", "LEADER", "MLEADER", "TABLE", "ATTDEF"],
    ),
    ("Block", &["INSERT", "BEDIT", "ATTEDIT", "XATTACH"]),
];

/// The No Selection quad's tab groups (label + creation commands).
pub fn quad_no_selection_groups() -> &'static [(&'static str, &'static [&'static str])] {
    QUAD_NO_SELECTION_COMMAND_GROUPS
}

#[cfg(test)]
mod quad_registry_tests {
    use super::*;

    #[test]
    fn quad_entity_tables_stay_unique() {
        let mut all: Vec<&str> = Vec::new();
        for (type_key, cmds) in QUAD_ENTITY_COMMANDS.iter() {
            assert!(!cmds.is_empty(), "no commands for {type_key}");
            for cmd in *cmds {
                assert_eq!(
                    *cmd,
                    cmd.to_ascii_uppercase(),
                    "quad commands must be upper-case command lines: {cmd}"
                );
                assert_eq!(
                    cmds.iter().filter(|c| **c == *cmd).count(),
                    1,
                    "duplicate command {cmd} in the {type_key} quad table"
                );
            }
            all.extend_from_slice(cmds);
        }
        assert!(all.contains(&"MOVE"), "generic modify must lead the tables");
    }

    #[test]
    fn quad_entity_commands_lookup() {
        let line = quad_entity_commands("Line");
        assert!(!line.is_empty());
        assert_eq!(quad_entity_commands("line"), line);
        assert_eq!(quad_entity_commands("LINE"), line);
        assert_eq!(
            quad_entity_commands("lwPOLYLINE"),
            quad_entity_commands("LwPolyline")
        );
        assert_eq!(quad_entity_commands("Hatch"), quad_entity_commands("HATCH"));
        assert!(quad_entity_commands("NotAnEntity").is_empty());
        assert!(quad_entity_commands("").is_empty());
    }
}
