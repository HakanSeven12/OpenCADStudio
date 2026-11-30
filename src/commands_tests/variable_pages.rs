//! The wiki's system variable pages (`docs/wiki/sysvars`) and the
//! variables the registry knows (`modules::registry::system_variables`)
//! name the same set: every variable has a reference page, and every page
//! is a variable the application answers.

use std::collections::BTreeSet;

/// Variables the application answers whose reference page is still to be
/// written. A page written takes its name off this list; a new variable
/// comes with its page instead of joining it.
const WITHOUT_PAGES: &[&str] = &[
    "ANNOMONITOR",
    "CANNOSCALEVALUE",
    "DIMADEC",
    "DIMALT",
    "DIMALTD",
    "DIMALTF",
    "DIMALTMZF",
    "DIMALTMZS",
    "DIMALTRND",
    "DIMALTTD",
    "DIMALTTZ",
    "DIMALTU",
    "DIMALTZ",
    "DIMAPOST",
    "DIMARCSYM",
    "DIMASZ",
    "DIMATFIT",
    "DIMAUNIT",
    "DIMAZIN",
    "DIMCEN",
    "DIMCLRD",
    "DIMCLRE",
    "DIMCLRT",
    "DIMDEC",
    "DIMDLE",
    "DIMDLI",
    "DIMDSEP",
    "DIMEXE",
    "DIMEXO",
    "DIMFRAC",
    "DIMFXL",
    "DIMFXLON",
    "DIMGAP",
    "DIMJOGANG",
    "DIMJUST",
    "DIMLFAC",
    "DIMLIM",
    "DIMLUNIT",
    "DIMLWD",
    "DIMLWE",
    "DIMMZF",
    "DIMMZS",
    "DIMPOST",
    "DIMRND",
    "DIMSAH",
    "DIMSCALE",
    "DIMSD1",
    "DIMSD2",
    "DIMSE1",
    "DIMSE2",
    "DIMSOXD",
    "DIMTAD",
    "DIMTALN",
    "DIMTDEC",
    "DIMTFAC",
    "DIMTFILL",
    "DIMTFILLCLR",
    "DIMTIH",
    "DIMTIX",
    "DIMTM",
    "DIMTMOVE",
    "DIMTOFL",
    "DIMTOH",
    "DIMTOL",
    "DIMTOLJ",
    "DIMTP",
    "DIMTSZ",
    "DIMTVP",
    "DIMTXT",
    "DIMTXTDIRECTION",
    "DIMTZIN",
    "DIMUPT",
    "DIMZIN",
    "DYNPICOORDS",
    "DYNPIFORMAT",
    "DYNPIVIS",
    "HPLAYER",
    "LAYLOCKFADECTL",
    "LOGFILEOFF",
    "LOGFILEON",
    "MEASUREMODE",
    "PERSPECTIVE",
    "PICKAUTO",
    "PICKFIRST",
    "PICKLOCKED",
    "REVCLOUDLAYER",
    "SCALEPICKMODE",
    "SELECTIONANNODISPLAY",
    "SELECTIONPREVIEWLIMIT",
    "STATUSBAR",
    "TABLELAYER",
    "USERI1",
    "USERI2",
    "USERI3",
    "USERI4",
    "USERI5",
    "USERR1",
    "USERR2",
    "USERR3",
    "USERR4",
    "USERR5",
    "USERS1",
    "USERS2",
    "USERS3",
    "USERS4",
    "USERS5",
    "VIEWPORTLAYER",
    "VPCONTROL",
];

fn pages() -> BTreeSet<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/wiki/sysvars");
    std::fs::read_dir(&dir)
        .expect("docs/wiki/sysvars")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if path.extension()? != "md" {
                return None;
            }
            Some(path.file_stem()?.to_str()?.to_ascii_uppercase())
        })
        .collect()
}

fn variables() -> BTreeSet<String> {
    crate::modules::registry::system_variables()
        .map(str::to_ascii_uppercase)
        .collect()
}

#[test]
fn every_variable_has_a_reference_page() {
    let missing: Vec<String> = variables()
        .difference(&pages())
        .filter(|name| !WITHOUT_PAGES.contains(&name.as_str()))
        .cloned()
        .collect();
    assert!(missing.is_empty(), "no page in docs/wiki/sysvars for: {missing:?}");
}

#[test]
fn every_reference_page_is_a_variable() {
    let extra: Vec<String> = pages().difference(&variables()).cloned().collect();
    assert!(extra.is_empty(), "pages in docs/wiki/sysvars with no variable behind them: {extra:?}");
}

#[test]
fn the_pages_still_to_write_are_not_written_yet() {
    let pages = pages();
    let written: Vec<&str> =
        WITHOUT_PAGES.iter().copied().filter(|name| pages.contains(*name)).collect();
    assert!(written.is_empty(), "take these off WITHOUT_PAGES, their page exists: {written:?}");
}
