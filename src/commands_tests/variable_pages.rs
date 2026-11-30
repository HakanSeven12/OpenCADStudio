//! The wiki's system variable pages (`docs/wiki/sysvars`) and the
//! variables the registry knows (`modules::registry::system_variables`)
//! name the same set: every variable has a reference page, and every page
//! is a variable the application answers.

use std::collections::BTreeSet;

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
    let missing: Vec<String> = variables().difference(&pages()).cloned().collect();
    assert!(missing.is_empty(), "no page in docs/wiki/sysvars for: {missing:?}");
}

#[test]
fn every_reference_page_is_a_variable() {
    let extra: Vec<String> = pages().difference(&variables()).cloned().collect();
    assert!(extra.is_empty(), "pages in docs/wiki/sysvars with no variable behind them: {extra:?}");
}
