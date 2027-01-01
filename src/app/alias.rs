//! Command aliases — short abbreviations typed at the command line that expand
//! to a full command (e.g. `L` → `LINE`). The alias table is the single source
//! of truth: it is loaded from a user-editable `aliases.pgp` file at startup and
//! consulted before every command dispatch (see `resolve_alias`), so users can
//! add, remap, or delete aliases without touching the app.
//!
//! File format mirrors the long-standing plain-text `.pgp` convention so it is
//! familiar and hand-editable, stored as `ocad.pgp`:
//!
//! ```text
//! ; lines beginning with a semicolon are comments
//! L,        *LINE
//! CC,       *COPYCLIP
//! ```
//!
//! An alias is the token left of the comma; the command is the token right of
//! it, with an optional leading `*`. Both are matched case-insensitively and
//! stored uppercased. Native builds use `ocad.pgp`; web builds store the same
//! PGP text in `localStorage`.

use super::OpenCADStudio;
use rustc_hash::FxHashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
pub(crate) use crate::command::aliases::{
    default_alias_rows, default_map, parse_pgp, pgp,
};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use crate::command::aliases::DEFAULT_ALIASES_PGP;

/// Path to the user's alias file, `<config>/ocad.pgp`. `None` when the platform
/// config base can't be resolved (headless, no `HOME`).
#[cfg(not(target_arch = "wasm32"))]
fn alias_file_path() -> Option<PathBuf> {
    // Tests read the shipped defaults: parallel tests seeding and migrating one
    // shared file race, and a half-written table fails unrelated alias tests.
    if cfg!(test) {
        return None;
    }
    Some(crate::config::config_dir()?.join("ocad.pgp"))
}

/// Path to the marker recording which default-alias version this profile has
/// seen, `<config>/ocad.pgp.version`. Kept alongside the alias file; its absence
/// means "predates versioning" (treated as version 1).
#[cfg(not(target_arch = "wasm32"))]
fn alias_version_file_path() -> Option<PathBuf> {
    Some(crate::config::config_dir()?.join("ocad.pgp.version"))
}

/// Read the default-version a profile has seen. `0` when no marker exists —
/// indistinguishable from a first-run of an already-seeded file, so migrate only
/// neutral additions (never removals) in that case.
#[cfg(not(target_arch = "wasm32"))]
fn read_alias_version(path: &PathBuf) -> u32 {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0)
}

/// Read the default-version a profile has seen from web `localStorage`.
#[cfg(target_arch = "wasm32")]
fn read_alias_version_web() -> u32 {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(WEB_ALIAS_VERSION_KEY).ok().flatten())
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0)
}

#[cfg(target_arch = "wasm32")]
const WEB_ALIAS_KEY: &str = "opencadstudio.aliases";

/// Version of the shipped default alias table. Bump this whenever the embedded
/// defaults add aliases or change a default target, so existing profiles can be
/// migrated forward (see `introduced_at` / `migrate_aliases`). Version 1 shipped
/// the pre-REDRAW table; version 2 introduced the REDRAW-family aliases; version 3
/// introduced HB (HATCHTOBACK); version 4 introduced ER (EXTERNALREFERENCES);
/// version 10 the block command-line forms and block editor shortcuts;
/// version 11 IO (INSERTOBJ); version 12 DLU (DATALINKUPDATE); version 13 SP
/// (SPELL); version 14 the multileader set (MLE, LEAD; LE and MLA retargeted,
/// MLR / MLAL / QL dropped); version 15 TS (TABLESTYLE) and CT (CTABLESTYLE);
/// version 16 dropped WO (WIPEOUT has no alias); version 17 DDLTYPE
/// (LINETYPE); version 19 DST, DDIM and DIMSTY (DIMSTYLE); version 23 the
/// defaults that never had a migration entry; version 24 the defaults added
/// after that (RECTANGLE and DTEXT among them).
const DEFAULT_ALIASES_VERSION: u32 = 24;

#[cfg(target_arch = "wasm32")]
const WEB_ALIAS_VERSION_KEY: &str = "opencadstudio.aliases.version";

/// The aliases introduced by a given version of the default table (1-indexed).
/// A profile that last saw version `V` receives each alias in versions `V+1..`
/// that it does not already define. Aliases introduced before `V`, even if the
/// user later removed them, are left alone so deliberate deletions survive.
fn introduced_at(version: u32) -> &'static [(&'static str, &'static str)] {
    match version {
        2 => &[
            ("R", "REDRAW"),
            ("RA", "REDRAWALL"),
            ("RE", "REGEN"),
            ("REA", "REGENALL"),
        ],
        3 => &[("HB", "HATCHTOBACK")],
        4 => &[("ER", "EXTERNALREFERENCES")],
        5 => &[("-ATT", "-ATTDEF")],
        6 => &[("VV", "QLAYER")],
        7 => &[("DV", "DVIEW")],
        8 => &[("-XR", "-XREF"), ("XC", "XCLIP"), ("ICL", "IMAGECLIP")],
        9 => &[("IAD", "IMAGEADJUST")],
        10 => &[
            ("-B", "-BLOCK"),
            ("-W", "-WBLOCK"),
            ("BC", "BCLOSE"),
            ("BS", "BSAVE"),
            ("BVS", "BVSTATE"),
            ("-ATE", "-ATTEDIT"),
            ("ATTE", "-ATTEDIT"),
        ],
        11 => &[("IO", "INSERTOBJ")],
        12 => &[("DLU", "DATALINKUPDATE")],
        13 => &[("SP", "SPELL")],
        14 => &[("MLE", "MLEADEREDIT"), ("LEAD", "LEADER")],
        15 => &[("TS", "TABLESTYLE"), ("CT", "CTABLESTYLE")],
        17 => &[("DDLTYPE", "LINETYPE")],
        19 => &[("DST", "DIMSTYLE"), ("DDIM", "DIMSTYLE"), ("DIMSTY", "DIMSTYLE")],
        20 => &[("-HATCH", "HATCH")],
        21 => &[("-MTEXT", "MTEXT")],
        22 => &[("-TEXT", "TEXT")],
        // Shipped before the table was versioned, or added later without
        // an entry here: profiles made before then never received them
        // (D for DIMSTYLE among them).
        23 => &[
            ("AI", "ASSISTANT"), ("ATT", "ATTDEF"), ("B", "BLOCK"), ("BE", "BEDIT"),
            ("BH", "HATCH"), ("BO", "BOUNDARY"), ("CH", "PROPERTIES"), ("COL", "COLOR"),
            ("CP", "COPY"), ("CUBE", "NAVVCUBE"), ("CYL", "CYLINDER"), ("D", "DIMSTYLE"),
            ("DL", "DATALINK"), ("DR", "DRAWORDER"), ("DS", "DSETTINGS"),
            ("DX", "DATAEXTRACTION"), ("EPDF", "EXPORTPDF"), ("EXP", "EXPORT"),
            ("FSHOT", "FLATSHOT"), ("GD", "GRADIENT"), ("IAT", "IMAGEATTACH"),
            ("I", "INSERT"), ("IN", "INTERSECT"), ("JOG", "DIMJOGGED"),
            ("LINEWEIGHT", "LWEIGHT"), ("LT", "LINETYPE"), ("LTS", "LTSCALE"),
            ("LW", "LWEIGHT"), ("MLS", "MLEADERSTYLE"), ("MO", "PROPERTIES"),
            ("MUL", "MULTIPLE"), ("ORBIT", "3DORBIT"), ("OS", "OSNAP"),
            ("PSOLID", "POLYSOLID"), ("PS", "PSPACE"), ("PU", "PURGE"), ("REN", "RENAME"),
            ("SEC", "SECTION"), ("SET", "SETVAR"), ("SHA", "SHADEMODE"), ("SN", "SNAP"),
            ("S", "STRETCH"), ("ST", "STYLE"), ("SU", "SUBTRACT"), ("TB", "TABLE"),
            ("TH", "THICKNESS"), ("TOR", "TORUS"), ("UNHIDE", "UNISOLATEOBJECTS"),
            ("UNI", "UNION"), ("VSM", "VISUALSTYLES"), ("V", "VIEW"), ("WE", "WEDGE"),
            ("W", "WBLOCK"), ("ZIP", "ETRANSMIT"), ("Z", "ZOOM"),
        ],
        // Added to the table after version 23 without a version of their own.
        24 => &[
            ("-BMAKE", "-BLOCK"),
            ("-WB", "-WBLOCK"),
            ("3DMOVE", "MOVE"),
            ("3DO", "3DORBIT"),
            ("3DSCALE", "SCALE"),
            ("ALIGN3D", "3DALIGN"),
            ("AMPOWERDIM", "POWERDIM"),
            ("AMSURFSYM", "SURFSYM"),
            ("AMWELDSYM", "WELDSYM"),
            ("ARRAY3D", "3DARRAY"),
            ("BHATCH", "HATCH"),
            ("BLE", "BLEND"),
            ("BLOCKSPALETTE", "BLOCKPALETTE"),
            ("BMAKE", "BLOCK"),
            ("CCONSTRAINT", "GCCOINCIDENT"),
            ("CLR", "CLEAR"),
            ("COLOUR", "COLOR"),
            ("CONSTRUCTIONLINE", "XLINE"),
            ("DC", "ADCENTER"),
            ("DDCOLOR", "COLOR"),
            ("DDSTYLE", "STYLE"),
            ("DDUNITS", "UNITS"),
            ("DESELALL", "DESELECT"),
            ("DIMJOG", "DIMJOGGED"),
            ("DIMTED", "DIMTEDIT"),
            ("DOUGHNUT", "DONUT"),
            ("DRE", "DIMEDIT"),
            ("DRM", "DRAWINGRECOVERY"),
            ("DSPACE", "DIMSPACE"),
            ("DTEXT", "TEXT"),
            ("DWGPROP", "DWGPROPS"),
            ("EATTEXT", "DATAEXTRACTION"),
            ("ECONSTRAINT", "GCEQUAL"),
            ("FITSPLINE", "SPLINEFIT"),
            ("FXCONSTRAINT", "GCFIX"),
            ("IMAGE", "IMAGEATTACH"),
            ("LAS", "LAYERSTATE"),
            ("LAYOUTPANEL", "LAYOUTMANAGER"),
            ("LCONSTRAINT", "GCCOLLINEAR"),
            ("LMAN", "LAYERSTATE"),
            ("MIRROR3D", "3DMIRROR"),
            ("MTEDIT", "TEXTEDIT"),
            ("NCOPYALL", "NCOPY"),
            ("OP", "OPTIONS"),
            ("PASTE", "PASTECLIP"),
            ("PCONSTRAINT", "GCPARALLEL"),
            ("PLOTSTYLEPANEL", "PLOTSTYLEEDITOR"),
            ("PLUGINS", "PLUGINMANAGER"),
            ("PREFERENCES", "OPTIONS"),
            ("PROPS", "PROPERTIES"),
            ("PSELECT", "SELECT"),
            ("PYR", "PYRAMID"),
            ("QCONSTRAINT", "GCPERPENDICULAR"),
            ("QL", "LEADER"),
            ("QLEADER", "LEADER"),
            ("RECTANGLE", "RECTANG"),
            ("REG", "REGION"),
            ("ROTATE3D", "3DROTATE"),
            ("SCALE3D", "SCALE"),
            ("SCR", "SCRIPT"),
            ("SELH", "SELHANDLES"),
            ("SELSIM", "SELECTSIMILAR"),
            ("SL", "SLICE"),
            ("SOLIDCHAMFER", "CHAMFEREDGE"),
            ("SOLIDFILLET", "FILLETEDGE"),
            ("STPOUT", "STEPOUT"),
            ("SYCONSTRAINT", "GCSYMMETRIC"),
            ("TCONSTRAINT", "GCTANGENT"),
            ("TEDIT", "TEXTEDIT"),
            ("VCONSTRAINT", "GCVERTICAL"),
            ("VPSYNC", "SYNCPVIEWPORTS"),
            ("VS", "VSCURRENT"),
            ("WB", "WBLOCK"),
        ],
        _ => &[],
    }
}

/// Defaults a version changed: `(alias, old command, new command)`, an empty
/// new command dropping the alias. Applied only where the profile still holds
/// the old default.
fn retargeted_at(version: u32) -> &'static [(&'static str, &'static str, &'static str)] {
    match version {
        14 => &[
            ("LE", "LEADER", "QLEADER"),
            ("MLA", "MLEADERADD", "MLEADERALIGN"),
            ("MLR", "MLEADERREMOVE", ""),
            ("MLAL", "MLEADERALIGN", ""),
            ("QL", "QLEADER", ""),
        ],
        16 => &[("WO", "WIPEOUT", "")],
        18 => &[("T", "TEXT", "MTEXT")],
        _ => &[],
    }
}

/// Fold the defaults introduced after `from_version` into `stored`, adding only
/// aliases the user does not already define (so overrides and custom targets
/// are preserved, and nothing already present is overwritten). Returns whether
/// any alias was added.
fn migrate_aliases(stored: &mut FxHashMap<String, String>, from_version: u32) -> bool {
    if from_version >= DEFAULT_ALIASES_VERSION {
        return false;
    }
    let mut changed = false;
    for version in from_version + 1..=DEFAULT_ALIASES_VERSION {
        for (alias, old, new) in retargeted_at(version) {
            if stored
                .get(*alias)
                .is_some_and(|cmd| cmd.eq_ignore_ascii_case(old))
            {
                if new.is_empty() {
                    stored.remove(*alias);
                } else {
                    stored.insert(alias.to_string(), new.to_string());
                }
                changed = true;
            }
        }
        for (alias, cmd) in introduced_at(version) {
            let key = alias.to_uppercase();
            if stored.contains_key(&key) {
                continue;
            }
            stored.insert(key, cmd.to_uppercase());
            changed = true;
        }
    }
    changed
}

/// Serialize an `alias → command` map to `.pgp` text with a header and aligned
/// columns, sorted by alias for a stable, diffable file.
pub(super) fn to_pgp(map: &FxHashMap<String, String>) -> String {
    let mut rows: Vec<(&String, &String)> = map.iter().collect();
    rows.sort_by(|a, b| a.0.cmp(b.0));
    let mut out = String::from(
        "; OpenCADStudio command aliases.\n\
         ; Format:  ALIAS,*COMMAND   (lines starting with ';' are comments)\n\
         ; Edit here or via the ALIASEDIT command. One alias per line.\n\n",
    );
    for (alias, cmd) in rows {
        out.push_str(&format!("{:<10}*{}\n", format!("{alias},"), cmd));
    }
    out
}

/// Load the alias table at boot. Native reads `ocad.pgp`; web reads the same
/// text from `localStorage`. Missing or unavailable storage falls back to the
/// embedded defaults.
pub(super) fn load_aliases() -> FxHashMap<String, String> {
    // After any migration the caller's key differs; we shadow `path` here so
    // the version marker maps one-to-one with the alias file that produced it.
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(path) = alias_file_path() else {
            return default_map();
        };
        match std::fs::read_to_string(&path) {
            Ok(body) => {
                let mut map = parse_pgp(&body);
                let seen = alias_version_file_path()
                    .map(|vp| read_alias_version(&vp))
                    .unwrap_or(0);
                if migrate_aliases(&mut map, seen) {
                    // Persist the merged table, and only if that succeeds advance
                    // the version marker so a later launch retries the merge
                    // (otherwise the new aliases would be lost for good while the
                    // marker claimed they were delivered).
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    if std::fs::write(&path, to_pgp(&map)).is_ok() {
                        if let Some(vp) = alias_version_file_path() {
                            let _ = std::fs::write(&vp, DEFAULT_ALIASES_VERSION.to_string());
                        }
                    }
                }
                map
            }
            Err(_) => {
                // No file yet — copy the shipped default file, best-effort, and
                // mark it as current so a later upgrade merges only new aliases.
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(&path, DEFAULT_ALIASES_PGP);
                if let Some(vp) = alias_version_file_path() {
                    let _ = std::fs::write(&vp, DEFAULT_ALIASES_VERSION.to_string());
                }
                default_map()
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    {
        let Some(storage) =
            web_sys::window().and_then(|window| window.local_storage().ok().flatten())
        else {
            return default_map();
        };
        let stored = storage.get_item(WEB_ALIAS_KEY).ok().flatten();
        return match stored {
            Some(body) => {
                let mut map = parse_pgp(&body);
                let seen = read_alias_version_web();
                if migrate_aliases(&mut map, seen) {
                    // Only advance the version marker once the migrated table is
                    // actually stored, so a failed set_item leaves the marker
                    // behind and the merge is retried next launch.
                    if storage.set_item(WEB_ALIAS_KEY, &to_pgp(&map)).is_ok() {
                        let _ = storage
                            .set_item(WEB_ALIAS_VERSION_KEY, &DEFAULT_ALIASES_VERSION.to_string());
                    }
                }
                map
            }
            None => {
                let _ =
                    storage.set_item(WEB_ALIAS_VERSION_KEY, &DEFAULT_ALIASES_VERSION.to_string());
                default_map()
            }
        };
    }
}

/// Persist the alias table to native `ocad.pgp` or web `localStorage`.
pub(super) fn save_map(map: &FxHashMap<String, String>) -> std::io::Result<()> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(path) = alias_file_path() else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, to_pgp(map))
    }

    #[cfg(target_arch = "wasm32")]
    {
        let Some(storage) =
            web_sys::window().and_then(|window| window.local_storage().ok().flatten())
        else {
            return Ok(());
        };
        storage
            .set_item(WEB_ALIAS_KEY, &to_pgp(map))
            .map_err(|_| std::io::Error::other("browser alias storage unavailable"))?;
        return Ok(());
    }
}

/// Workbook rows (alias, command) as PGP lines; Export's header row is left out.
fn alias_rows_as_pgp(rows: &[Vec<String>]) -> String {
    let header = |cell: &str, english: &str, local: &str| {
        cell.eq_ignore_ascii_case(english) || cell == local
    };
    let (alias, command) = (crate::t!("Alias"), crate::t!("Command"));
    let mut text = String::new();
    for (i, row) in rows.iter().enumerate() {
        let cell = |k: usize| row.get(k).map_or("", |c| c.trim());
        if i == 0 && header(cell(0), "Alias", &alias) && header(cell(1), "Command", &command) {
            continue;
        }
        text.push_str(&format!("{},*{}\n", cell(0), cell(1)));
    }
    text
}

impl OpenCADStudio {
    /// Merge into the working buffer only. Apply persists; closing can discard.
    pub(super) fn import_alias_pgp(&mut self, bytes: &[u8]) {
        // A workbook is the two columns Export writes (#3444): read its rows
        // as PGP lines so they pass the same checks.
        let text = if bytes.starts_with(b"PK\x03\x04") {
            match crate::app::annotation_data::workbook_first_sheet_rows(bytes) {
                Ok(rows) => alias_rows_as_pgp(&rows),
                Err(error) => {
                    self.command_line.push_error(&format!("PGP: {error}"));
                    return;
                }
            }
        } else {
            pgp::decode(bytes)
        };
        let parsed = pgp::parse(&text);
        let known = crate::app::commands::command_names();
        let mut rows: FxHashMap<String, String> = self
            .alias_editor.alias_editor_rows
            .iter()
            .filter(|(a, c)| !a.is_empty() && !c.is_empty())
            .cloned()
            .collect();
        let mut imported = 0;
        let mut unsupported = std::collections::BTreeSet::new();
        for (alias, target) in parsed {
            let command = pgp::canonical(&target);
            if known.iter().any(|name| name.eq_ignore_ascii_case(&command)) {
                rows.insert(alias, command);
                imported += 1;
            } else {
                unsupported.insert(target);
            }
        }
        if imported > 0 {
            self.alias_editor.alias_editor_rows = rows.into_iter().collect();
            self.alias_editor.alias_pending_add = false;
            self.alias_editor.sort_rows();
            self.alias_editor.alias_reset_confirm = false;
        }
        self.alias_editor.alias_import_report = if imported == 0 && unsupported.is_empty() {
            crate::t!("PGP: no valid aliases found. The working rows were not changed.")
                .into_owned()
        } else {
            crate::tf!(
                "PGP: {} alias(es) loaded for review; {} unsupported command(s) skipped. No changes activated. Apply to save.",
                imported,
                unsupported.len()
            )
            .into_owned()
        };
        self.command_line.push_info(&self.alias_editor.alias_import_report);
        // Unsupported AutoCAD/Civil 3D commands are an expected compatibility
        // limitation, not import errors. Keep full diagnostics out of the UI.
        log::info!("PGP import: {imported} aliases; unsupported targets: {unsupported:?}");
    }

    /// Rewrite the leading command token through the alias table, leaving any
    /// arguments after the first whitespace untouched. Returns `None` when the
    /// verb is not an alias, so the caller passes the original string through
    /// unchanged. Keyed uppercase so lowercase aliases from scripts/plugins
    /// (which bypass the command line's verb-uppercasing) still resolve.
    pub(super) fn resolve_alias(&self, cmd: &str) -> Option<String> {
        let (verb, rest) = match cmd.split_once(char::is_whitespace) {
            Some((v, r)) => (v, Some(r)),
            None => (cmd, None),
        };
        let upper = verb.to_uppercase();
        let canon = match self.command_aliases.get(&upper) {
            Some(canon) => canon.clone(),
            // Localized command names (LINEA, CIRCULO, -CAPA…) type straight in,
            // keeping any `_` / `.` prefix for the dispatch below.
            None => {
                let name = upper.trim_start_matches(['_', '.']);
                let prefix = &upper[..upper.len() - name.len()];
                let mut english = pgp::canonical(name);
                if english == name {
                    // `_` asks for the English command by name: no Polish there.
                    if prefix.contains('_') {
                        return None;
                    }
                    english = self.polish_command(name)?.to_string();
                }
                format!("{prefix}{english}")
            }
        };
        Some(match rest {
            Some(r) => format!("{canon} {r}"),
            None => canon,
        })
    }

    /// The command a Polish name (LINIA, ROZCIĄGNIJ, or a prefix only one
    /// command shares, such as ROZC) stands for, while the interface is in
    /// Polish. A name that is already a command of its own, built in or a
    /// plugin's, stays that command.
    fn polish_command(&self, name: &str) -> Option<&'static str> {
        let polish = crate::i18n::loader()
            .current_languages()
            .first()
            .is_some_and(|language| language.language.as_str() == "pl");
        self.polish_command_for(name, polish)
    }

    fn polish_command_for(&self, name: &str, polish: bool) -> Option<&'static str> {
        if !polish || self.is_command_name(name) {
            return None;
        }
        crate::command::aliases::polish::command(name)
    }

    /// Whether `name` is a command in its own right, built in or a plugin's.
    fn is_command_name(&self, name: &str) -> bool {
        let bare = name.trim_start_matches('-');
        crate::app::commands::command_names()
            .iter()
            .copied()
            .chain(self.command_line.dynamic_commands.iter().map(String::as_str))
            .any(|command| {
                command.eq_ignore_ascii_case(name) || command.eq_ignore_ascii_case(bare)
            })
    }

    /// The aliases that are not OCS's own: added or changed ones, and
    /// OCS's the user took out, with an empty command.
    pub(in crate::app) fn own_aliases(&self) -> std::collections::BTreeMap<String, String> {
        crate::ui::cui::share::own_entries(
            &self.command_aliases,
            &default_map().into_iter().collect(),
        )
    }

    /// Put imported `aliases` in effect: one with an empty command is taken
    /// out, one for a command OCS does not have is left out and named.
    pub(in crate::app) fn take_in_aliases(
        &mut self,
        aliases: &std::collections::BTreeMap<String, String>,
    ) {
        if aliases.is_empty() {
            return;
        }
        let mut map = self.command_aliases.clone();
        let mut unknown = Vec::new();
        let own = crate::ui::cui::command::user_commands(self.cui.resolved());
        for (alias, target) in aliases {
            let alias = alias.trim().to_uppercase();
            let command = pgp::canonical(target.trim()).to_uppercase();
            let verb = command.split_whitespace().next().unwrap_or_default();
            if command.is_empty() {
                map.remove(&alias);
            } else if self.is_command_name(verb)
                || own.iter().any(|c| c.name.eq_ignore_ascii_case(verb))
            {
                map.insert(alias, command);
            } else {
                unknown.push(format!("{alias} ({command})"));
            }
        }
        if !unknown.is_empty() {
            self.command_line.push_error(&crate::tr!(
                "cui",
                "import-aliases-left",
                aliases = unknown.join(", ")
            ));
        }
        self.set_command_aliases(map);
    }

    /// Whether pasted `text` is a command to run, not text for the drawing: one
    /// line whose leading `>` is followed at once by the name of a command or
    /// an alias (`>UCS Z 90`).
    pub(super) fn is_pasted_command_line(&self, text: &str) -> bool {
        let Some(line) = text.trim_end().strip_prefix('>') else {
            return false;
        };
        let verb = line.split(char::is_whitespace).next().unwrap_or_default();
        if verb.is_empty() || line.contains(['\r', '\n']) {
            return false;
        }
        let resolved = self.resolve_alias(verb);
        let name = resolved.as_deref().unwrap_or(verb);
        self.is_command_name(name.trim_start_matches(['\'', '_', '.']))
    }

    /// Replace the alias table (from the editor), persist it, and mirror it into
    /// the command line so autocomplete reflects the edits immediately.
    pub(super) fn set_command_aliases(&mut self, map: FxHashMap<String, String>) {
        let _ = save_map(&map);
        self.command_line.command_aliases = map.clone();
        self.command_aliases = map;
    }

    /// Reset the working rows to the shipped defaults; Apply puts them in
    /// effect.
    pub(super) fn reset_aliases_to_defaults(&mut self) {
        self.alias_editor.alias_editor_rows = default_alias_rows();
        self.alias_editor.alias_pending_add = false;
        self.alias_editor.alias_reset_confirm = false;
    }

    /// A pending add finishes once its draft row (row 0) has both an alias
    /// and a command; it then becomes a regular row. Called by the draft
    /// row's check button — typing alone never finishes it.
    pub(super) fn finish_pending_alias_add(&mut self) {
        if !self.alias_editor.alias_pending_add {
            return;
        }
        if let Some((alias, command)) = self.alias_editor.alias_editor_rows.first() {
            if !alias.trim().is_empty() && !command.trim().is_empty() {
                self.alias_editor.alias_pending_add = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_merges_supported_aliases_without_activating_them() {
        let mut app = OpenCADStudio::new_for_test();
        let original = app.command_aliases.clone();
        app.alias_editor.alias_editor_rows = vec![("KEEP".into(), "LINE".into()), ("E".into(), "ERASE".into())];
        app.import_alias_pgp(
            concat!(
                "E,*BORRA\n",
                "E,*EMPALME\n",
                "SQ,*SCP\n",
                "CIVIL,*AECCUNSUPPORTED\n",
                "NOTEPAD,START NOTEPAD,1,,\n",
            )
            .as_bytes(),
        );
        assert!(app
            .alias_editor.alias_editor_rows
            .contains(&("E".into(), "FILLET".into())));
        assert!(app.alias_editor.alias_editor_rows.contains(&("SQ".into(), "UCS".into())));
        assert!(app
            .alias_editor.alias_editor_rows
            .contains(&("KEEP".into(), "LINE".into())));
        assert!(!app
            .alias_editor.alias_editor_rows
            .iter()
            .any(|(a, _)| a == "CIVIL" || a == "NOTEPAD"));
        assert_eq!(
            app.command_aliases, original,
            "import must not activate or persist aliases"
        );
        let staged = app.alias_editor.alias_editor_rows.clone();
        app.import_alias_pgp(b"; no aliases\n");
        assert_eq!(app.alias_editor.alias_editor_rows, staged);
    }

    /// Polish names resolve only in Polish, and never over a command's own
    /// name, a plugin's included.
    #[test]
    fn polish_names_resolve_only_in_polish_and_never_over_a_command() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(app.polish_command_for("ROZC", true), Some("STRETCH"));
        assert_eq!(app.polish_command_for("LINIA", true), Some("LINE"));
        assert_eq!(app.polish_command_for("ROZC", false), None);
        assert_eq!(app.polish_command_for("LINE", true), None);
        app.command_line.dynamic_commands.push("ODSUN".into());
        assert_eq!(app.polish_command_for("ODSUN", true), None);
        assert_eq!(app.polish_command_for("ODSUŃ", true), Some("OFFSET"));
    }

    /// Every Polish name stands for a command this application has.
    #[test]
    fn every_polish_name_stands_for_a_command() {
        let app = OpenCADStudio::new_for_test();
        let unknown: Vec<String> = crate::command::aliases::polish::NAMES
            .iter()
            .filter(|(_, command)| !app.is_command_name(command))
            .map(|(name, command)| format!("{name} → {command}"))
            .collect();
        assert!(unknown.is_empty(), "not commands: {unknown:?}");
        // Typed in English, no command is read as a Polish abbreviation of
        // another one.
        let taken: Vec<String> = crate::command::aliases::polish::NAMES
            .iter()
            .filter_map(|(_, command)| {
                let read = crate::command::aliases::polish::command(command)?;
                (read != *command).then(|| format!("{command} → {read}"))
            })
            .collect();
        assert!(taken.is_empty(), "English names read as Polish: {taken:?}");
    }

    fn map(pairs: &[(&str, &str)]) -> FxHashMap<String, String> {
        pairs
            .iter()
            .map(|(a, c)| (a.to_string(), c.to_string()))
            .collect()
    }

    /// An existing profile that predates the REDRAW and HB aliases gains exactly the
    /// new defaults, with every pre-existing mapping kept.
    #[test]
    fn migration_adds_new_defaults_preserving_existing() {
        let mut stored = map(&[("L", "LINE"), ("Z", "ZOOM"), ("HI", "HIDE")]);
        let changed = migrate_aliases(&mut stored, 0);
        assert!(changed, "migrating from v0 to v3 must add defaults");
        assert_eq!(stored.get("R").map(String::as_str), Some("REDRAW"));
        assert_eq!(stored.get("RA").map(String::as_str), Some("REDRAWALL"));
        assert_eq!(stored.get("RE").map(String::as_str), Some("REGEN"));
        assert_eq!(stored.get("REA").map(String::as_str), Some("REGENALL"));
        assert_eq!(stored.get("HB").map(String::as_str), Some("HATCHTOBACK"));
        // Existing entries must survive untouched.
        assert_eq!(stored.get("L").map(String::as_str), Some("LINE"));
        assert_eq!(stored.get("Z").map(String::as_str), Some("ZOOM"));
        assert_eq!(stored.get("HI").map(String::as_str), Some("HIDE"));
    }

    /// A user-defined mapping for an alias that collides with a new default is
    /// never overwritten by the migration.
    #[test]
    fn migration_preserves_user_override_of_new_alias() {
        let mut stored = map(&[("R", "REGEN")]);
        let changed = migrate_aliases(&mut stored, 0);
        assert!(changed);
        assert_eq!(
            stored.get("R").map(String::as_str),
            Some("REGEN"),
            "user's R=REGEN override must win over default R=REDRAW"
        );
    }

    /// A profile already at the current version is left untouched — deliberate
    /// removals are not resurrected on later launches.
    #[test]
    fn migration_is_noop_at_current_version() {
        let mut stored = map(&[("L", "LINE")]);
        let changed = migrate_aliases(&mut stored, DEFAULT_ALIASES_VERSION);
        assert!(
            !changed,
            "a current profile must not be re-migrated (preserves deletions)"
        );
        assert_eq!(stored.len(), 1);
        assert_eq!(stored.get("L").map(String::as_str), Some("LINE"));
    }

    /// Migrating a mid-range profile (one that saw v1) pulls in v2's and v3's
    /// additions, not hypothetical earlier ones.
    #[test]
    fn migration_from_version_one_adds_v2_and_v3_aliases() {
        let mut stored = map(&[("L", "LINE")]);
        let changed = migrate_aliases(&mut stored, 1);
        assert!(changed);
        assert_eq!(stored.get("R").map(String::as_str), Some("REDRAW"));
        assert_eq!(stored.get("RA").map(String::as_str), Some("REDRAWALL"));
        assert_eq!(stored.get("RE").map(String::as_str), Some("REGEN"));
        assert_eq!(stored.get("REA").map(String::as_str), Some("REGENALL"));
        assert_eq!(stored.get("HB").map(String::as_str), Some("HATCHTOBACK"));
    }

    /// Migrating a profile that saw v2 pulls in v3's HB addition only.
    #[test]
    fn migration_from_version_two_adds_v3_aliases() {
        let mut stored = map(&[("L", "LINE")]);
        let changed = migrate_aliases(&mut stored, 2);
        assert!(changed);
        assert_eq!(stored.get("R"), None);
        assert_eq!(stored.get("HB").map(String::as_str), Some("HATCHTOBACK"));
    }

    /// The defaults that no version introduced: a profile of any age has them.
    /// Do not add to this list. A new default goes into a new version in
    /// `introduced_at`.
    #[rustfmt::skip]
    const IN_EVERY_PROFILE: &[(&str, &str)] = &[
        ("3O", "3DORBIT"), ("A", "ARC"), ("AA", "AREA"), ("ADC", "ADCENTER"),
        ("AL", "ALIGN"), ("AR", "ARRAY"), ("ATE", "ATTEDIT"), ("BAP", "BREAKATPOINT"),
        ("BR", "BREAK"), ("C", "CIRCLE"), ("CC", "COPYCLIP"), ("CHA", "CHAMFER"),
        ("CO", "COPY"), ("CX", "CUTCLIP"), ("DAL", "DIMALIGNED"), ("DAN", "DIMANGULAR"),
        ("DBA", "DIMBASELINE"), ("DBR", "DIMBREAK"), ("DCE", "DIMCENTER"), ("DCO", "DIMCONTINUE"),
        ("DDI", "DIMDIAMETER"), ("DE", "DESELECT"), ("DED", "DIMEDIT"), ("DI", "DIST"),
        ("DIV", "DIVIDE"), ("DJL", "DIMJOGLINE"), ("DJO", "DIMJOGGED"), ("DLI", "DIMLINEAR"),
        ("DO", "DONUT"), ("DOR", "DIMORDINATE"), ("DRA", "DIMRADIUS"), ("DT", "TEXT"),
        ("E", "ERASE"), ("ED", "DDEDIT"), ("EL", "ELLIPSE"), ("EX", "EXTEND"),
        ("EXT", "EXTRUDE"), ("F", "FILLET"), ("FI", "FILTER"), ("G", "GROUP"),
        ("H", "HATCH"), ("HE", "HATCHEDIT"), ("HI", "HIDE"), ("INF", "INTERFERE"),
        ("J", "JOIN"), ("L", "LINE"), ("LA", "LAYERS"), ("LE", "QLEADER"),
        ("LEN", "LENGTHEN"), ("LI", "LIST"), ("M", "MOVE"), ("MA", "MATCHPROP"),
        ("ME", "MEASURE"), ("MEA", "MEASUREGEOM"), ("MI", "MIRROR"), ("ML", "MLINE"),
        ("MLA", "MLEADERALIGN"), ("MLC", "MLEADERCOLLECT"), ("MLD", "MLEADER"), ("MS", "MSPACE"),
        ("MT", "MTEXT"), ("MV", "MVIEW"), ("O", "OFFSET"), ("P", "PAN"),
        ("PC", "PASTECLIP"), ("PE", "PEDIT"), ("PL", "PLINE"), ("PO", "POINT"),
        ("POL", "POLYGON"), ("PR", "PROPERTIES"), ("PW", "PLOTWINDOW"), ("QP", "QUICKPRINT"),
        ("QS", "QSELECT"), ("REC", "RECT"), ("REV", "REVOLVE"), ("RO", "ROTATE"),
        ("SA", "SELECTALL"), ("SC", "SCALE"), ("SO", "SOLID"), ("SPE", "SPLINEDIT"),
        ("SPL", "SPLINE"), ("SS", "STRETCH"), ("SSM", "SHEETSET"), ("T", "MTEXT"),
        ("TOL", "TOLERANCE"), ("TP", "TOOLPALETTES"), ("TR", "TRIM"), ("U", "UNDO"),
        ("UG", "UNGROUP"), ("UN", "UNITS"), ("X", "EXPLODE"), ("XA", "XATTACH"),
        ("XL", "XLINE"), ("XR", "XREF"),
    ];

    /// The default table as version 23 had it.
    fn defaults_of_version_23() -> FxHashMap<String, String> {
        let mut table = map(IN_EVERY_PROFILE);
        for version in 2..=23 {
            table.extend(map(introduced_at(version)));
        }
        assert_eq!(table.len(), 183);
        table
    }

    /// The defaults `stored` lacks or has with another command.
    fn missed(stored: &FxHashMap<String, String>) -> Vec<String> {
        let mut missed: Vec<String> = default_map()
            .into_iter()
            .filter(|(alias, command)| stored.get(alias) != Some(command))
            .map(|(alias, command)| format!("{alias} = {command}"))
            .collect();
        missed.sort();
        missed
    }

    /// The table got more defaults after version 23 with no new version, so
    /// profiles of version 23 never received them.
    #[test]
    fn a_profile_of_version_23_gets_the_defaults_added_after_it() {
        let mut stored = defaults_of_version_23();
        migrate_aliases(&mut stored, 23);
        for (alias, command) in [("RECTANGLE", "RECTANG"), ("DTEXT", "TEXT")] {
            assert_eq!(stored.get(alias).map(String::as_str), Some(command));
        }
        assert_eq!(missed(&stored), [""; 0]);
    }

    /// What the user did with the aliases stays: one of their own, and a
    /// default they removed.
    #[test]
    fn a_profile_of_version_23_keeps_what_the_user_changed() {
        let mut stored = defaults_of_version_23();
        stored.insert("DTEXT".into(), "MTEXT".into());
        stored.remove("L");
        assert!(migrate_aliases(&mut stored, 23));
        assert_eq!(stored.get("DTEXT").map(String::as_str), Some("MTEXT"));
        assert_eq!(stored.get("L"), None);
    }

    /// Every default reaches the oldest profile. One that does not was added
    /// to the table without a version: increase `DEFAULT_ALIASES_VERSION` and
    /// list it in `introduced_at`.
    #[test]
    fn every_default_reaches_an_old_profile() {
        let mut stored = map(IN_EVERY_PROFILE);
        migrate_aliases(&mut stored, 1);
        assert_eq!(missed(&stored), [""; 0]);
        assert_eq!(stored.len(), default_map().len());
    }
}
