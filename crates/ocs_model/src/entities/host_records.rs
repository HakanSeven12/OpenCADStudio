//! Which extended data the program reads itself.
//!
//! A record of any other application is only carried along for the plugin or
//! program that wrote it: it cannot change what is drawn, so writing one is
//! no reason to rebuild the drawing. A name that is not listed here counts as
//! foreign, so a name the program starts to read belongs here; the test
//! `every_record_the_program_reads_is_listed` finds a missing one.

use document::entities::EntityType;
use document::Document;

/// Starts of the names used by AutoCAD and its verticals, and by this program.
const OWN_PREFIXES: [&str; 5] = ["AC", "ADESK", "AEC", "OCS", "OPENAEC_IFC_"];

const OWN_NAMES: [&str; 9] = [
    "BDM_DB",
    "HATCHBACKGROUNDCOLOR",
    "ISSLICE",
    "PE_URL",
    "PLOTTRANSPARENCY",
    "REVCLOUDPROPS",
    "SPMDOCUNIQUE",
    "TEXTMASK",
    "THICKNESSDEPTH",
];

/// Whether the program itself reads the extended data of `application`.
pub fn read_by_program(application: &str) -> bool {
    let name = application.to_ascii_uppercase();
    name.is_empty()
        // A line's string name is stored under any `...Name` application.
        || name.ends_with("NAME")
        || OWN_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
        || OWN_NAMES.contains(&name.as_str())
}

/// Whether `a` and `b` are the same but for extended data that `read` says
/// nothing in the program looks at.
pub fn differ_only_in_foreign_records(
    document: &Document,
    a: &EntityType,
    b: &EntityType,
    read: &dyn Fn(&str) -> bool,
) -> bool {
    let without_foreign = |entity: &EntityType| {
        let mut entity = entity.clone();
        let data = &mut entity.common_mut().extended_data;
        let kept: Vec<_> = data
            .records()
            .iter()
            .filter(|record| read(&record.application_name))
            .cloned()
            .collect();
        let raw: Vec<_> = std::mem::take(&mut data.raw_dwg_eed)
            .into_iter()
            .filter(|(application, _)| {
                document
                    .app_ids
                    .iter()
                    .find(|entry| entry.handle.value() == *application)
                    .is_none_or(|entry| read(&entry.name))
            })
            .collect();
        data.clear();
        for record in kept {
            data.add_record(record);
        }
        data.raw_dwg_eed = raw;
        entity
    };
    a.common().extended_data != b.common().extended_data && without_foreign(a) == without_foreign(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder)
            .expect("a source folder")
            .flatten()
        {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }

    /// A file without its unit tests.
    fn program_text(path: &Path) -> String {
        let text = std::fs::read_to_string(path)
            .expect("a source file")
            .replace("\r\n", "\n")
            + "\n";
        let mut parts = text.split("\n#[cfg(test)]\nmod ");
        let mut program = parts.next().unwrap_or_default().to_string();
        for part in parts {
            let inline = part.lines().next().is_some_and(|line| line.ends_with('{'));
            let end = if inline { "\n}\n\n" } else { "\n" };
            program.push_str(part.split_once(end).map_or("", |(_, rest)| rest));
        }
        program
    }

    /// Constants of the document library, which this test cannot look up.
    const LIBRARY_CONSTANTS: [(&str, &str); 2] = [
        ("CENTERLINE_XDATA_APPLICATION", "OCS_CENTERLINE"),
        ("CENTERMARK_XDATA_APPLICATION", "OCS_CENTERMARK"),
    ];

    /// Named in the program, but not as a record it reads: what an exported
    /// model carries for the programs that render it, a class of objects, the
    /// program's own name on the desktop, and other words in those functions.
    const NOT_READ: [&str; 8] = [
        "AVE_ENTITY_MATERIAL",
        "AVE_FINISH",
        "AVE_MATERIAL",
        "AVE_RENDER",
        "ObjectDBX Classes",
        "io.github.HakanSeven12.OpenCadStudio",
        "plugin_xdata_value",
        "wasm32",
    ];

    /// What a parameter that holds a record name is called.
    const NAME_PARAMETERS: [&str; 4] = ["app", "app_name", "application", "application_name"];

    fn is_word(c: char) -> bool {
        c.is_alphanumeric() || c == '_'
    }

    /// The names in `text`: each `"NAME"`, and each `CONSTANT` without its path.
    fn names_in(text: &str) -> Vec<&str> {
        let mut names = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find(|c: char| c == '"' || is_word(c)) {
            rest = &rest[start..];
            let end = match rest.strip_prefix('"') {
                Some(literal) => literal.find('"').map_or(rest.len(), |end| end + 2),
                None => rest.find(|c: char| !is_word(c)).unwrap_or(rest.len()),
            };
            let name = &rest[..end];
            let constant = name.len() > 1
                && name.starts_with(|c: char| c.is_ascii_uppercase())
                && !name.contains(|c: char| c.is_lowercase());
            if name.starts_with('"') || constant {
                names.push(name);
            }
            rest = &rest[end..];
        }
        names
    }

    fn last_word(text: &str) -> &str {
        text.rsplit(|c: char| !is_word(c)).next().unwrap_or(text)
    }

    /// What `text` lists up to the bracket that closes the list.
    fn arguments(text: &str) -> Vec<&str> {
        let mut found = Vec::new();
        let mut start = 0;
        let mut depth = 0;
        let mut quoted = false;
        for (at, c) in text.char_indices() {
            match c {
                '"' => quoted = !quoted,
                _ if quoted => {}
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' | '|' if depth == 0 => {
                    found.push(&text[start..at]);
                    break;
                }
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    found.push(&text[start..at]);
                    start = at + 1;
                }
                _ => {}
            }
        }
        found
    }

    /// Which argument holds a record name, not counting `self`.
    fn name_position(parameters: &str) -> Option<usize> {
        arguments(parameters)
            .into_iter()
            .filter(|parameter| last_word(parameter.trim()) != "self")
            .position(|parameter| {
                parameter.split_once(':').is_some_and(|(name, kind)| {
                    NAME_PARAMETERS.contains(&name.trim()) && kind.trim().ends_with("str")
                })
            })
    }

    /// The functions in `text`, declared with `start`, that are given a record
    /// name, and which argument that is.
    fn functions<'a>(text: &'a str, start: &'a str) -> impl Iterator<Item = (&'a str, usize)> {
        text.match_indices(start).filter_map(move |(at, _)| {
            let (name, parameters) = text[at + start.len()..].split_once('(')?;
            Some((name.split('<').next()?, name_position(parameters)?))
        })
    }

    /// The same for the closures in `text`.
    fn closures(text: &str) -> impl Iterator<Item = (&str, usize)> {
        text.match_indices(" = |").filter_map(|(at, start)| {
            Some((
                last_word(&text[..at]),
                name_position(&text[at + start.len()..])?,
            ))
        })
    }

    /// The function around `at`.
    fn function_around(text: &str, at: usize) -> &str {
        let start = text[..at].rfind("fn ").unwrap_or(0);
        let rest = &text[at..];
        let ends = ["\n}\n", "\n    }\n"];
        let end = ends
            .iter()
            .filter_map(|end| rest.find(end))
            .min()
            .unwrap_or(rest.len());
        &text[start..at + end]
    }

    /// The pieces of `text` in which a record is named: next to
    /// `application_name`, anywhere in a function that takes the name out as
    /// text to look at it later, and where a call takes a name.
    fn places<'a>(text: &'a str, helpers: &[(&str, usize)]) -> Vec<&'a str> {
        let mut places = Vec::new();
        for (at, field) in text.match_indices("application_name") {
            let after = text[at + field.len()..].trim_start();
            if [".as_str(", ".as_ref(", ".to_", ".trim("]
                .iter()
                .any(|as_text| after.starts_with(as_text))
            {
                places.push(function_around(text, at));
            }
            let start = text[..at]
                .rfind([';', '{', '}', ',', '|', '&'])
                .map_or(0, |start| start + 1);
            let end = text[at..]
                .find([';', '{', '}', ',', '|', '&'])
                .map_or(text.len(), |end| at + end);
            places.push(&text[start..end]);
        }
        for (at, _) in text.match_indices('(') {
            let called = &text[..at];
            let name = last_word(called);
            let direct = ["get_record", "remove_record"].contains(&name)
                || called.ends_with("ExtendedDataRecord::new");
            let positions = helpers.iter().filter(|(helper, _)| *helper == name);
            for position in positions
                .map(|(_, position)| *position)
                .chain(direct.then_some(0))
            {
                places.extend(arguments(&text[at + 1..]).get(position));
            }
        }
        places
    }

    #[test]
    fn every_record_the_program_reads_is_listed() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        for folder in ["src", "crates"] {
            sources(&root.join(folder), &mut files);
        }
        let texts: Vec<String> = files
            .iter()
            .filter(|path| {
                let path = path.strip_prefix(&root).unwrap_or(path).to_string_lossy();
                !path.contains("test") && !path.contains("ocs_plugin_api")
            })
            .map(|path| program_text(path))
            .collect();

        let mut constants = std::collections::HashMap::<&str, Vec<&str>>::new();
        for (name, value) in LIBRARY_CONSTANTS {
            constants.entry(name).or_default().push(value);
        }
        for text in &texts {
            for (at, _) in text.match_indices("const ") {
                let Some((declared, _)) = text[at + 6..].split_once(';') else {
                    continue;
                };
                let Some((name, value)) = declared.split_once(':') else {
                    continue;
                };
                let values = names_in(value)
                    .into_iter()
                    .filter(|value| value.starts_with('"'));
                constants
                    .entry(name.trim())
                    .or_default()
                    .extend(values.map(|value| value.trim_matches('"')));
            }
        }
        let shared: Vec<_> = texts
            .iter()
            .flat_map(|text| functions(text, "pub fn "))
            .collect();
        let mut read = std::collections::BTreeSet::new();
        for text in &texts {
            let helpers: Vec<_> = functions(text, "fn ")
                .chain(closures(text))
                .chain(shared.iter().copied())
                .collect();
            for place in places(text, &helpers) {
                for name in names_in(place) {
                    if name.starts_with('"') {
                        read.insert(name.trim_matches('"'));
                    } else {
                        let values = constants.get(name);
                        assert!(values.is_some(), "no value found for {name} in: {place}");
                        read.extend(values.into_iter().flatten());
                    }
                }
            }
        }
        assert!(
            read.len() > 40,
            "the search no longer finds the names: {read:?}"
        );
        let missing: Vec<_> = read
            .iter()
            .filter(|name| !read_by_program(name) && !NOT_READ.contains(name))
            .collect();
        assert!(
            missing.is_empty(),
            "read by the program, but not listed: {missing:?}"
        );
    }

    #[test]
    fn a_plugin_record_is_foreign() {
        for name in [
            "OPENINFRA",
            "OPENINFRA_ID",
            "OPENINFRA_THING",
            "DEMO_SURVEY",
        ] {
            assert!(!read_by_program(name), "{name}");
        }
    }
}
