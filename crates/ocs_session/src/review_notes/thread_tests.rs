use super::thread::*;

const TWO: &str = "Reviewer Name, 2026-12-17:\nWall thickness does not match section A-A.\n\nDrafter Name, 2026-12-18:\nFixed in rev C, see detail 4.";

fn loose(body: &str) -> Entry {
    Entry {
        author: None,
        date: None,
        body: body.into(),
    }
}

#[test]
fn parse_two_entries() {
    let e = parse(TWO);
    assert_eq!(e.len(), 2);
    assert_eq!(e[0].author.as_deref(), Some("Reviewer Name"));
    assert_eq!(e[0].date.as_deref(), Some("2026-12-17"));
    assert_eq!(e[0].body, "Wall thickness does not match section A-A.");
    assert_eq!(e[1].author.as_deref(), Some("Drafter Name"));
    assert_eq!(e[1].body, "Fixed in rev C, see detail 4.");
}

#[test]
fn parse_name_with_a_comma() {
    assert_eq!(
        parse("Smith, J., 2026-12-17:\nText")[0].author.as_deref(),
        Some("Smith, J.")
    );
}

#[test]
fn parse_keeps_text_before_the_first_header() {
    let e = parse("loose note\n\nA, 2026-12-17:\nx");
    assert_eq!(e[0], loose("loose note"));
    assert_eq!(e[1].author.as_deref(), Some("A"));
    assert_eq!(e[1].body, "x");
}

#[test]
fn parse_keeps_text_with_no_header() {
    assert_eq!(parse("just text"), vec![loose("just text")]);
}

#[test]
fn parse_keeps_blank_lines_inside_a_body() {
    assert_eq!(parse("A, 2026-12-17:\none\n\ntwo")[0].body, "one\n\ntwo");
}

#[test]
fn a_line_without_an_iso_date_is_not_a_header() {
    assert_eq!(parse("A, yesterday:\nx"), vec![loose("A, yesterday:\nx")]);
    assert_eq!(parse(", 2026-12-17:\nx"), vec![loose(", 2026-12-17:\nx")]);
}

#[test]
fn a_date_needs_its_dashes() {
    assert_eq!(parse("A, 2026/12/17:\nx"), vec![loose("A, 2026/12/17:\nx")]);
}

#[test]
fn plain_from_attribute_reads_a_stacked_fraction() {
    assert_eq!(plain_from_attribute("", Some("\\S1^2; in")), "1/2 in");
    assert_eq!(plain_from_attribute("", Some("\\S3#4;")), "3/4");
}

#[test]
fn parse_empty_text_has_no_entries() {
    assert!(parse("").is_empty());
    assert!(parse("  \n").is_empty());
}

#[test]
fn parse_reads_windows_line_ends() {
    let e = parse("A, 2026-12-17:\r\nx\r\n\r\nB, 2026-12-18:\r\ny");
    assert_eq!(e.len(), 2);
    assert_eq!(e[0].body, "x");
}

#[test]
fn append_to_empty_text() {
    assert_eq!(append("", "A", "2026-12-17", "x"), "A, 2026-12-17:\nx");
}

#[test]
fn append_puts_one_blank_line_between_entries() {
    assert_eq!(
        append("A, 2026-12-17:\nx\n\n\n", "B", "2026-12-18", "y\n"),
        "A, 2026-12-17:\nx\n\nB, 2026-12-18:\ny"
    );
}

#[test]
fn append_then_parse_gives_the_entries_back() {
    let t = append(TWO, "Reviewer Name", "2026-12-19", "Thanks.");
    let e = parse(&t);
    assert_eq!(e.len(), 3);
    assert_eq!(e[2].date.as_deref(), Some("2026-12-19"));
    assert_eq!(e[2].body, "Thanks.");
}

#[test]
fn mtext_from_plain_escapes_and_breaks_lines() {
    assert_eq!(mtext_from_plain("a\\b {c}\nd"), "a\\\\b \\{c\\}\\Pd");
}

#[test]
fn plain_from_attribute_prefers_the_embedded_mtext() {
    assert_eq!(plain_from_attribute("ignored", Some("x\\Py")), "x\ny");
}

#[test]
fn plain_from_attribute_strips_format_codes() {
    assert_eq!(
        plain_from_attribute("", Some("{\\C1;red}\\P\\fArial|b1;z")),
        "red\nz"
    );
}

#[test]
fn plain_from_attribute_reads_a_down_saved_single_line() {
    // DWG older than 2018 keeps the MTEXT paragraph codes as literal text.
    assert_eq!(plain_from_attribute("x\\Py", None), "x\ny");
}

#[test]
fn plain_and_mtext_round_trip() {
    let p = "C:\\temp {draft}\nline 2";
    assert_eq!(plain_from_attribute("", Some(&mtext_from_plain(p))), p);
}
