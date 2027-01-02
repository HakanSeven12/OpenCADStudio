//! The words the file uses: control names, shortcut keys, right-click menu
//! aliases.

use crate::ui::cui::ribbon::ButtonStyle;
use crate::ui::cui::ControlKind;

/// The name the file gives control `kind`.
pub fn control_name(kind: ControlKind) -> &'static str {
    match kind {
        ControlKind::Layer => "LayerControl",
        ControlKind::Color => "OPTColorControl",
        ControlKind::Linetype => "LineTypeControl",
        ControlKind::Lineweight => "LineWeightControl",
        ControlKind::PlotStyle => "PlotStyleControl",
        ControlKind::TextStyle => "TextStyleControl",
        ControlKind::DimStyle => "DimensionStyleControl",
        ControlKind::TableStyle => "TableStyleControl",
        ControlKind::MleaderStyle => "MLeaderStyleControl",
        ControlKind::VisualStyle => "VisualStyleControl",
        ControlKind::NamedView => "ViewControl",
        ControlKind::Ucs => "UCSControl",
        ControlKind::Workspace => "WorkspaceControl",
        ControlKind::ViewportScale => "ViewportScaleControl",
        ControlKind::UndoList => "UndoListControl",
        ControlKind::RedoList => "RedoListControl",
        ControlKind::SwitchWindows => "SwitchWindowsControl",
        ControlKind::UserInterface => "UserInterfaceControl",
        ControlKind::DimLayer => "DimLayerControl",
        ControlKind::MleaderLayer => "MLeaderLayerControl",
        ControlKind::CenterLayer => "CenterLayerControl",
        ControlKind::VisibilityState => "VisibilityStateControl",
        ControlKind::TextStyleGallery => "TextStyleGalleryControl",
        ControlKind::TextFormatLists => "TextFormatListsControl",
        ControlKind::TextFormat => "TextFormatControl",
        ControlKind::XrefFade => "XrefFadeControl",
        ControlKind::TextLayer => "TextLayerControl",
        ControlKind::TextFind => "TextFindControl",
        ControlKind::TextHeight => "TextHeightControl",
        ControlKind::Transparency => "TransparencyControl",
    }
}

/// The control the file names `name`; `None` for one OCS lacks.
pub fn control_from_name(name: &str) -> Option<ControlKind> {
    let name = name.trim();
    ControlKind::ALL
        .into_iter()
        .find(|kind| control_name(*kind).eq_ignore_ascii_case(name))
        .or_else(|| {
            OTHER_CONTROLS
                .iter()
                .find(|(other, _)| other.eq_ignore_ascii_case(name))
                .map(|(_, kind)| *kind)
        })
}

/// Other names files give a control OCS has.
pub(super) const OTHER_CONTROLS: &[(&str, ControlKind)] = &[
    ("AcBlockVisibilitiesCombo", ControlKind::VisibilityState),
    ("AcCenterLayerCombo", ControlKind::CenterLayer),
    ("AcDimensionStyleCombo", ControlKind::DimStyle),
    ("AcDimLayerCombo", ControlKind::DimLayer),
    ("AcLinetypeCombo", ControlKind::Linetype),
    ("AcLineWeightCombo", ControlKind::Lineweight),
    ("AcMleaderLayerCombo", ControlKind::MleaderLayer),
    ("AcMultiLeaderStyleCombo", ControlKind::MleaderStyle),
    ("AcNamedUcsCombo", ControlKind::Ucs),
    ("AcNamedViewControl", ControlKind::NamedView),
    ("AcObjectColorCombo", ControlKind::Color),
    ("AcOpenDrawingsList", ControlKind::SwitchWindows),
    ("AcPlotStyleCombo", ControlKind::PlotStyle),
    ("AcRibbonFindTextControl", ControlKind::TextFind),
    ("AcTableStyleCombo", ControlKind::TableStyle),
    ("AcTextLayerCombo", ControlKind::TextLayer),
    ("AcTextStyleCombo", ControlKind::TextStyle),
    ("AcTFontSizeCombo", ControlKind::TextHeight),
    ("AcTransparencySlider", ControlKind::Transparency),
    ("AcVisualStyleGalleryControl", ControlKind::VisualStyle),
    ("AcXDwgFadingSlider", ControlKind::XrefFade),
];

/// Buttons files name by what they do or toggle instead of by a command,
/// and the OCS command that does it.
pub(super) const TOGGLES: &[(&str, &str)] = &[
    (
        "AcAnnoConstraintFormToggleButton",
        "cconstraintform_annotational",
    ),
    ("AcAuthorPaletteCommandToggleButton", "bauthorpalette"),
    (
        "AcBlockConstraintStatusToggleButton",
        "bconstatusmode_toggle",
    ),
    ("AcBlocksPaletteCommandToggleButton", "blockpalette"),
    ("AcBlockVisibilityHideButton", "bvhide"),
    ("AcBlockVisibilityModeButton", "bvmode_toggle"),
    ("AcBlockVisibilityShowButton", "bvshow"),
    ("AcBlockVisibilityStatesButton", "bvstate_dialog"),
    ("AcCommandLineCommandToggleButton", "commandlinetoggle"),
    ("AcCountPaletteCommandToggleButton", "countlist"),
    ("AcDesignCenterCommandToggleButton", "adcenter"),
    (
        "AcDynaConstraintFormToggleButton",
        "cconstraintform_dynamic",
    ),
    (
        "AcExternalReferencesCommandToggleButton",
        "externalreferences",
    ),
    ("AcFileTabToggleButton", "filetab"),
    (
        "AcGeometrycleanupPaletteCommandToggleButton",
        "geometrycleanupopen",
    ),
    ("AcGroupBoundBoxToggleButton", "groupdisplaymode_toggle"),
    ("AcGroupSelectionToggleButton", "togglegroups"),
    ("AcLayerCommandToggleButton", "layers_2"),
    ("AcLayoutTabToggleButton", "layouttab"),
    ("AcParametersManagerCommandToggleButton", "parameters"),
    ("AcPerspectiveToggleButton", "persp"),
    (
        "AcProjectAutoTrimCommandToggleButton",
        "surfaceautotrim_toggle",
    ),
    ("AcPropertiesCommandToggleButton", "properties"),
    ("AcQuickCalcCommandToggleButton", "quickcalc"),
    ("AcRibbonCommandButtonViewportJoin", "vpjoin"),
    ("AcSheetSetManagerCommandToggleButton", "sheetset"),
    (
        "AcSurfaceAssociativityToggleButton",
        "surfaceassociativity_toggle",
    ),
    (
        "AcSurfaceModelingModeToggleButton",
        "surfacemodelingmode_toggle",
    ),
    ("AcToolPaletteCommandToggleButton", "toolpalettes"),
    ("AcUcsiconToggleButton", "ucsicon_toggle"),
    ("AcViewCubeToggleButton", "navvcube"),
    ("AcVisualStylesCommandToggleButton", "visualstyles"),
    ("AeccCommandLineCommandToggleButton", "commandlinetoggle"),
    ("AeccDesignCenterCommandToggleButton", "adcenter"),
    (
        "AeccExternalReferencesCommandToggleButton",
        "externalreferences",
    ),
    ("AeccLayerCommandToggleButton", "layers_2"),
    ("AeccPropertiesCommandToggleButton", "properties"),
    ("AeccQuickCalcCommandToggleButton", "quickcalc"),
    ("AeccSheetSetCommandToggleButton", "sheetset"),
    ("AeccToolPaletteCommandToggleButton", "toolpalettes"),
];

/// Lists of files of other programs OCS has a window for instead: shown as a
/// button that runs the command, large or small.
pub(super) const LIST_BUTTONS: &[(&str, &str, ButtonStyle)] = &[
    (
        "AcInsertGalleryControl",
        "insert",
        ButtonStyle::LargeVertical,
    ),
    (
        "AcLayerStateCombo",
        "layerstate",
        ButtonStyle::SmallWithText,
    ),
];

/// Lists of a drawing setting's choices in files of other programs, without
/// commands in the file: the `OcsId` of OCS's own list and the commands in it.
pub(super) const OPTION_LISTS: &[(&str, &str, &[&str])] = &[
    (
        "AcATTMODEDataBoundDropDown",
        "ATTMODE_DROPDOWN",
        &["attmode1", "attmode2", "attmode0"],
    ),
    (
        "AcFrameDataBoundDropDown",
        "FRAMES_DROPDOWN",
        &["frames0", "frames1", "frames2", "frames3"],
    ),
    (
        "AcUOSNAPDataBoundDropDown",
        "UOSNAP_DROPDOWN",
        &["uosnap1", "uosnap0", "uosnap2"],
    ),
];

/// The OCS command a button named `id` runs, if it has one.
pub(super) fn toggle_command(id: &str) -> Option<&'static str> {
    TOGGLES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(id.trim()))
        .map(|(_, command)| *command)
}

/// What files of other programs start for something OCS does too, and the
/// command line that does it here. A file keeps its own macro: only what
/// runs and shows is OCS's. A name with `AECC` or `AEC` in front of the one
/// OCS uses needs no entry (see [`own_line`]).
pub const OTHER_COMMANDS: &[(&str, &str)] = &[
    ("(AI_TILEDVP 1 NIL)", "VPORTS SINGLE"),
    ("(AI_TILEDVP 2 \"_H\")", "VPORTS 2H"),
    ("(AI_TILEDVP 2 \"_V\")", "VPORTS 2V"),
    ("(AI_TILEDVP 3 \"_A\")", "VPORTS 3A"),
    ("(AI_TILEDVP 3 \"_B\")", "VPORTS 3B"),
    ("(AI_TILEDVP 3 \"_H\")", "VPORTS 3H"),
    ("(AI_TILEDVP 3 \"_L\")", "VPORTS 3L"),
    ("(AI_TILEDVP 3 \"_R\")", "VPORTS 3R"),
    ("(AI_TILEDVP 3 \"_V\")", "VPORTS 3V"),
    ("(AI_TILEDVP 4 NIL)", "VPORTS 4"),
    ("3DFORBIT", "3DORBIT"),
    ("AECCADDPARCELSEGMENTLABELS", "ADDPARCELSEGMENTLABEL"),
    ("AECCADDSURFACEPOINT", "SURFACEADDPOINT"),
    ("AECCCREATEALIGNMENTENTITIES", "CREATEALIGNMENT"),
    ("AECCCREATECATCHMENTFROMSURFACE", "SURFACECATCHMENT"),
    ("AECCCREATEPROFILEFROMSURFACE", "CREATESURFACEPROFILE"),
    ("AECCCREATEQUICKPROFILE", "QUICKPROFILE"),
    ("AECCCREATESECTIONVIEW", "CREATESECTIONVIEWS"),
    ("AECCCREATESURFACEWATERDROP", "WATERDROP"),
    ("AECCCREATESVFIGUREFROMOBJECT", "CREATESURVEYFIGURE"),
    ("AECCDELETESURFACEPOINT", "SURFACEDELETEPOINT"),
    ("AECCEDITFEATUREELEVS", "EDITFEATURELINE"),
    ("AECCEDITSURFACESWAPEDGE", "SURFACESWAPEDGE"),
    ("AECCRAISELOWERSURFACE", "SURFACERAISE"),
    ("AECCSIMPLIFYSURFACE", "SURFACESIMPLIFY"),
    ("AECCSMOOTHSURFACE", "SURFACESMOOTH"),
    ("AECCSURFACEEXTRACTOBJECTS", "SURFACEEXTRACT"),
    ("AI_DRAWORDER ABOVE", "DRAWORDER_ABOVE"),
    ("AI_DRAWORDER BACK", "DRAWORDER_BACK"),
    ("AI_DRAWORDER FRONT", "DRAWORDER_FRONT"),
    ("AI_DRAWORDER UNDER", "DRAWORDER_UNDER"),
    ("AI_SELALL", "SELECTALL"),
    ("BREPLACE", "BLOCKREPLACE"),
    // Where the location comes from is asked in OCS's window.
    ("GEOGRAPHICLOCATION B", "GEOGRAPHICLOCATION"),
    ("GEOGRAPHICLOCATION F", "GEOGRAPHICLOCATION"),
    ("GEOGRAPHICLOCATION M", "GEOGRAPHICLOCATION"),
    ("MREDO", "REDO"),
    ("MREDO 1", "REDO"),
    ("NEWVIEW", "-VIEW S"),
];

/// The command line OCS runs for the first entry `row` of a macro, where a
/// file calls the command something else; `None` where OCS has no other
/// name for it. (Where OCS knows a name both with and without the prefix,
/// the two are one command.)
fn own_line(row: &str) -> Option<String> {
    let bare = row.trim_start_matches('\'');
    let quote = &row[..row.len() - bare.len()];
    if let Some((_, own)) = OTHER_COMMANDS
        .iter()
        .find(|(other, _)| other.eq_ignore_ascii_case(bare))
    {
        return Some(format!("{quote}{own}"));
    }
    let own = bare
        .strip_prefix("AECC")
        .or_else(|| bare.strip_prefix("AEC"))?;
    has_command(own.split(' ').next()?).then(|| format!("{quote}{own}"))
}

/// Whether OCS has command `name`, those of the Architecture, MEP, Mechanical, Plant and Civil tabs included.
pub fn has_command(name: &str) -> bool {
    static NAMES: std::sync::OnceLock<rustc_hash::FxHashSet<&'static str>> =
        std::sync::OnceLock::new();
    NAMES
        .get_or_init(|| {
            crate::command::all_registered_command_names()
                .into_iter()
                .chain(crate::command::command_start_names())
                .chain(crate::modules::civil::COMMANDS.iter().copied())
                .chain(crate::modules::arch::COMMANDS.iter().copied())
                .chain(crate::modules::mep::COMMANDS.iter().copied())
                .chain(crate::modules::mechanical::COMMANDS.iter().copied())
                .chain(crate::modules::plant::COMMANDS.iter().copied())
                .collect()
        })
        .contains(name)
}

/// The macro a `$M=$(if,test,one,other)` macro most likely runs, for its
/// picture and where the test cannot be worked out: the last one, but not
/// one that only closes what the other opens. `None` for any other macro.
pub fn wrapped_macro(macro_: &str) -> Option<&str> {
    let text = macro_.trim().strip_prefix("$M=")?.trim_start();
    let inner = text.get(..5).filter(|s| s.eq_ignore_ascii_case("$(if,"))?;
    let text = text[inner.len()..].trim_end().strip_suffix(')')?;
    let mut depth = 0usize;
    let parts: Vec<&str> = text
        .split(|c| {
            match c {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                _ => {}
            }
            c == ',' && depth == 0
        })
        .collect();
    let closes = |part: &str| {
        let command = cli_command(part);
        ["CLOSE", "HIDE", "OFF"]
            .iter()
            .any(|end| command.ends_with(end))
    };
    let choices = parts.get(1..)?;
    choices
        .iter()
        .rev()
        .find(|part| !closes(part))
        .or(choices.last())
        .copied()
        .filter(|part| !part.trim().is_empty())
}

/// Whether `alias` names a right-click menu rather than a pull-down one.
pub fn is_shortcut_menu_alias(alias: &str) -> bool {
    use crate::ui::cui::shortcut;
    let alias = alias.trim();
    shortcut::FIXED
        .iter()
        .any(|a| a.eq_ignore_ascii_case(alias))
        || shortcut::object_kind(&alias.to_ascii_uppercase()).is_some()
}

/// A macro without the `^C^C` in front.
pub fn without_cancels(macro_: &str) -> &str {
    let mut text = macro_.trim();
    while let Some(rest) = text.strip_prefix("^C").or_else(|| text.strip_prefix("^c")) {
        text = rest;
    }
    text
}

/// A label without the key other programs write behind it, after a tab
/// (`&Save⇥Ctrl+S`, or `\\t` spelled out): the menus show the key that runs
/// the command themselves.
pub fn without_key(label: &str) -> &str {
    let end = [label.find('\t'), label.find("\\t")]
        .into_iter()
        .flatten()
        .min();
    end.map_or(label, |end| label[..end].trim_end())
}

/// The command a macro starts: `^C^C_ZOOM _E` → `ZOOM`.
pub fn cli_command(macro_: &str) -> String {
    without_cancels(macro_)
        .trim_start_matches(['_', '.', '\'', '-', '+', ' '])
        .split([' ', ';'])
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase()
}

/// A label without its DIESEL: `$(if,$(getvar,GRIDMODE),!.,)&Grid` →
/// `&Grid`. The expressions tick or grey out an item from system variables
/// OCS does not keep, so they are left out, with the marks they would have
/// made (`!.` a tick, `~` greyed out). A label without any comes back as it is.
pub fn without_diesel(label: &str) -> std::borrow::Cow<'_, str> {
    if !label.contains("$(") && !label.starts_with(['~', '!']) {
        return std::borrow::Cow::Borrowed(label);
    }
    let mut out = String::with_capacity(label.len());
    let mut rest = label;
    while let Some(start) = rest.find("$(") {
        out.push_str(&rest[..start]);
        let mut depth = 0usize;
        let mut end = rest.len();
        for (i, c) in rest[start + 1..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = start + 1 + i + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    let mut text = out.as_str();
    loop {
        if let Some(after) = text.strip_prefix("!.") {
            text = after;
        } else if let Some(after) = text.strip_prefix('~') {
            text = after;
        } else {
            break;
        }
    }
    std::borrow::Cow::Owned(text.to_string())
}

/// What a macro types, entry by entry ([`macro_rows`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MacroRun {
    /// It starts with `^C`: what runs is cancelled first.
    pub cancel: bool,
    /// The entries, each answered with Enter: a command, an answer, an
    /// empty entry (Enter alone), a LISP expression, or `\` (wait for the
    /// user's input).
    pub rows: Vec<String>,
}

/// Whether `line` is written as a macro (cancels, `;`, control codes, or a
/// command marked `_`, `.`, `'` or `*`) rather than as a command line.
pub fn is_macro(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with(['^', '*', '_', '.', '\'']) || line.contains([';', '^', '\n'])
}

/// A macro as the entries it types: `^C^C_LINE;\;\;;` → cancel, then
/// `LINE`, a pause, a pause and Enter. `;` and `^M` end an entry (two in a
/// row type an empty one: Enter alone); a space inside an entry is an
/// Enter too, except where a command asks for text, as the script runner
/// feeds it; `\` waits for the user's input; other control codes (`^P`,
/// `^S`) are left out, but `^\\` types a `\\`; a `*` in front runs it once. The `_` and `.` that
/// mark an untranslated or built-in word go and the word is looked up in
/// capitals, as is the command a macro starts (a `'` before it stays: it
/// runs transparently). Quoted text and a LISP expression stay whole.
/// `None` for what OCS cannot run: a menu swap or DIESEL (`$M=…`), or only
/// cancels.
pub fn macro_rows(macro_: &str) -> Option<MacroRun> {
    let mut run = typed_rows(macro_)?;
    let command = run.rows.iter_mut().find(|row| !row.is_empty());
    if let Some((row, own)) = command.and_then(|row| own_line(row).map(|own| (row, own))) {
        *row = own;
    }
    Some(run)
}

/// [`macro_rows`] with the command as the macro itself names it.
fn typed_rows(macro_: &str) -> Option<MacroRun> {
    let mut text = macro_.trim();
    text = text.strip_prefix('*').unwrap_or(text);
    let mut cancel = false;
    loop {
        let rest = text.trim_start();
        match rest.get(..2) {
            Some(head) if head.eq_ignore_ascii_case("^C") => {
                cancel = true;
                text = &rest[2..];
            }
            _ => break,
        }
    }
    let text = text.trim_start();
    if text.starts_with('$') {
        return None;
    }
    let mut rows: Vec<String> = Vec::new();
    let mut entry = String::new();
    // A pause or a LISP expression stands alone: the end mark after it is
    // not an Enter of its own.
    let mut closed = false;
    let mut quoted = false;
    let mut depth = 0usize;
    let mut chars = text.chars();
    let end = |entry: &mut String, rows: &mut Vec<String>| {
        rows.push(std::mem::take(entry).trim().to_string());
    };
    while let Some(c) = chars.next() {
        if quoted {
            entry.push(c);
            quoted = c != '"';
            continue;
        }
        if depth > 0 {
            entry.push(c);
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                '"' => quoted = true,
                _ => {}
            }
            if depth == 0 {
                end(&mut entry, &mut rows);
                closed = true;
            }
            continue;
        }
        match c {
            ';' | '\n' => {}
            '\r' => continue,
            '^' => match chars.next() {
                Some('M' | 'm') => {}
                // The character itself, where a bare one waits.
                Some('\\') => {
                    closed = false;
                    entry.push('\\');
                    continue;
                }
                _ => continue,
            },
            '\\' => {
                if !entry.trim().is_empty() {
                    end(&mut entry, &mut rows);
                }
                entry.clear();
                rows.push("\\".to_string());
                closed = true;
                continue;
            }
            ' ' | '\t' if entry.trim().is_empty() => {
                // Spaces after a pause or a LISP expression, or at the
                // start of an entry.
                continue;
            }
            '(' if entry.trim().is_empty() => {
                entry.clear();
                depth = 1;
                entry.push(c);
                continue;
            }
            c => {
                if c == '"' {
                    quoted = true;
                }
                closed = false;
                entry.push(c);
                continue;
            }
        }
        // An end mark.
        if closed && entry.trim().is_empty() {
            closed = false;
            entry.clear();
        } else {
            end(&mut entry, &mut rows);
        }
    }
    if !entry.trim().is_empty() {
        end(&mut entry, &mut rows);
    }
    let mut first = true;
    for row in &mut rows {
        if row.is_empty() || row == "\\" || row.starts_with('(') {
            continue;
        }
        *row = row
            .split(' ')
            .enumerate()
            .map(|(i, word)| marked_word(word, first && i == 0))
            .collect::<Vec<_>>()
            .join(" ");
        first = false;
    }
    rows.retain(|row| row != "'");
    if rows.iter().all(String::is_empty) {
        return None;
    }
    Some(MacroRun { cancel, rows })
}

/// A word of a macro as OCS reads it: one marked `_` or `.` (and the
/// command, `command`) in capitals without the mark; a `'` before it stays.
fn marked_word(word: &str, command: bool) -> String {
    // Quoted text, and a path from here (`./my.lsp`).
    if word.starts_with(['"', '/']) || word.starts_with("./") || word.starts_with("../") {
        return word.to_string();
    }
    let quote = if word.starts_with('\'') { "'" } else { "" };
    let bare_quote = word.trim_start_matches('\'');
    let bare = bare_quote.trim_start_matches(['_', '.']);
    if command || bare.len() != word.len() {
        format!("{quote}{}", bare.to_ascii_uppercase())
    } else {
        word.to_string()
    }
}

/// The command line a macro stands for when it types one command and its
/// answers (`^C^C_ZOOM;_P` → `ZOOM P`); a command line comes back as it
/// is. `None` for one with pauses, Enters or LISP.
pub fn macro_as_line(macro_: &str) -> Option<String> {
    if !is_macro(macro_) {
        return Some(macro_.trim().to_string());
    }
    let run = macro_rows(macro_)?;
    run.rows
        .iter()
        .all(|row| !row.is_empty() && row != "\\" && !row.starts_with('('))
        .then(|| run.rows.join(" "))
}

/// The steps with a `_` in their name that the shipped ribbon sends as they
/// are, without a `^C^C`. `_TCELL`, `_PDFUL` and `_PCCROP` start several.
const CONTEXT_STEPS: [&str; 8] = [
    "_MTED",
    "_HATCHTAB",
    "_IMAGETAB",
    "_POWERDIMTAB",
    "_LAYOUTTAB",
    "_SSMTOGGLE",
    "_COUNTLISTTOGGLE",
    "_CIVILPOINTSMENU",
];

fn is_context_step(line: &str) -> bool {
    let verb = line.split_whitespace().next().unwrap_or_default();
    CONTEXT_STEPS.contains(&verb)
        || ["_TCELL", "_PDFUL", "_PCCROP", "_PCUNCROP"]
            .iter()
            .any(|start| verb.starts_with(start))
}

/// A point modifier a button sends (`_ENDP`, `_FROM`, ...): only these macro
/// words, so a button running INSERT or INTERSECT stays a command.
pub fn is_point_modifier(line: &str) -> bool {
    const WORDS: [&str; 17] = [
        "_ENDP", "_MID", "_INT", "_APPINT", "_EXT", "_CEN", "_GCEN", "_QUA", "_TAN", "_PER",
        "_PAR", "_INS", "_NOD", "_NEA", "_NON", "_FROM", "_M2P",
    ];
    WORDS
        .iter()
        .any(|word| line.trim().eq_ignore_ascii_case(word))
}

/// The command line a macro types once what runs is cancelled: without
/// the `^C^C` in front and the `_` or `.` of its first word (`^C^C_LINE` →
/// `LINE`, `^C^C_ZOOM EXTENTS` → `ZOOM EXTENTS`). A transparent `'` stays,
/// and so does the `_` of a tool of a contextual tab (`_HATCHTAB KIND 1`):
/// it is part of that name.
pub fn plain_line(macro_: &str) -> &str {
    let mut line = macro_.trim();
    if is_context_step(line) {
        return line;
    }
    while let Some(rest) = line.get(..2).filter(|c| c.eq_ignore_ascii_case("^C")) {
        line = line[rest.len()..].trim_start();
    }
    line.trim_start_matches(['_', '.']).trim_end()
}

/// Whether a macro names its command as another program does, where OCS
/// runs its own (see [`OTHER_COMMANDS`]). Not for a command line as typed.
pub fn has_other_name(macro_: &str) -> bool {
    is_macro(macro_)
        && typed_rows(macro_).is_some_and(|run| {
            run.rows
                .iter()
                .find(|row| !row.is_empty())
                .is_some_and(|row| own_line(row).is_some())
        })
}

/// What a drop-down's item or a panel's launcher holds for a macro: its
/// command line ([`plain_line`]), or the macro as it is where the line
/// alone would run something else: another program's name for a command,
/// a pause, LISP, a control code or a point modifier.
pub fn button_line(macro_: &str) -> &str {
    if is_point_modifier(macro_) {
        return macro_.trim();
    }
    let line = plain_line(macro_);
    if line.contains('\\') || line.starts_with(['(', '^']) || has_other_name(macro_) {
        return macro_.trim();
    }
    line
}

/// Whether a ribbon button's command runs entry by entry, as a menu item's
/// macro does, rather than as a line of the ribbon's own (whose `_` words
/// run as they are).
pub fn runs_as_macro(command: &str) -> bool {
    command.trim_start().starts_with(['^', '*', '\'', '$'])
        || command.contains('\\')
        || has_other_name(command)
}

/// The command line a tooltip names for a macro (`^C^C_ZOOM;_P` → `ZOOM P`,
/// `^C^C_LAYON` → `LAYON`), as the ribbon's own buttons hold it; the button
/// still runs the whole macro.
pub fn shown_line(macro_: &str) -> String {
    let macro_ = wrapped_macro(macro_).unwrap_or(macro_);
    macro_as_line(macro_).unwrap_or_else(|| plain_line(macro_).to_string())
}

/// The command a macro starts, as OCS looks it up: `^C^C_line` → `LINE`,
/// `'_zoom` → `'ZOOM`.
pub fn macro_command(macro_: &str) -> Option<String> {
    if let Some(inner) = wrapped_macro(macro_) {
        return macro_command(inner);
    }
    if !is_macro(macro_) {
        let verb = macro_.split_whitespace().next()?;
        return Some(verb.to_ascii_uppercase());
    }
    let row = macro_rows(macro_)?
        .rows
        .into_iter()
        .find(|row| !row.is_empty() && row != "\\")?;
    // A LISP expression names the command it runs:
    // `(command "_draworder" …)` → `DRAWORDER`.
    if row.starts_with('(') {
        if let Some(verb) = lisp_command(&row) {
            return Some(verb);
        }
    }
    Some(row)
}

/// The command the first `(command "…")` of a LISP expression runs, in
/// capitals without its `_`, `.` or `'`.
fn lisp_command(lisp: &str) -> Option<String> {
    let lower = lisp.to_ascii_lowercase();
    let at = lower.find("(command")? + "(command".len();
    let rest = lisp[at..].trim_start().strip_prefix('"')?;
    let word = rest.split('"').next()?;
    let verb = word.trim_start_matches(['\'', '_', '.']);
    (!verb.is_empty() && !verb.contains(char::is_whitespace)).then(|| verb.to_ascii_uppercase())
}

/// A shortcut as the file writes it: the modifiers (`Ctrl+Shift`), and
/// the key, a character or a named key (`F1`, `Del`).
pub struct KeyCombo {
    pub modifiers: String,
    pub key: String,
}

impl KeyCombo {
    /// From the text a menu shows, e.g. `Ctrl+Shift+S`.
    pub fn from_text(text: &str) -> Option<KeyCombo> {
        let text = text.trim();
        // A `+` key itself: `Ctrl++`.
        let (modifiers, key) = match text.strip_suffix("++") {
            Some(mods) => (mods, "+"),
            None => match text.rsplit_once('+') {
                Some((mods, key)) => (mods, key),
                None => ("", text),
            },
        };
        (!key.is_empty()).then(|| KeyCombo {
            modifiers: modifiers.to_string(),
            key: key.to_string(),
        })
    }

    /// The text a menu shows.
    pub fn text(&self) -> String {
        if self.modifiers.is_empty() {
            self.key.clone()
        } else {
            format!("{}+{}", self.modifiers, self.key)
        }
    }

    /// A single character is written as one, a named key as a virtual key.
    pub fn is_char(&self) -> bool {
        self.key.chars().count() == 1
    }
}
