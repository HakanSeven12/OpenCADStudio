use super::*;

struct RepeatedWarnings;

impl Format for RepeatedWarnings {
    fn name(&self) -> &str {
        "Test format"
    }
    fn extensions(&self) -> &[&str] {
        &["test"]
    }
    fn read(&self, _: &[u8]) -> Result<(Document, Vec<document::Loss>), document::Error> {
        unreachable!("save warning test does not read files")
    }
    fn write(&self, _: &Document) -> Result<(Vec<u8>, Vec<document::Loss>), document::Error> {
        let losses = [(0x6D,"position"),(0x6E,"position"),(0x6F,"angle")]
            .into_iter().map(|(handle, category)| document::Loss {
                handle: Some(document::Handle::new(handle)),
                message: format!("dimension 0x{handle:X} graphics retained with numerical rounding ({category}); first p5"),
            }).collect();
        Ok((Vec::new(), losses))
    }
}

#[test]
fn save_confirmation_groups_owners_but_raw_conversion_diagnostics_remain_complete() {
    let document = Document::new();
    let raw = external_losses(&document, &RepeatedWarnings).unwrap();
    assert_eq!(raw.len(), 3);
    assert!(raw[0].contains("0x6D"));
    assert!(raw[1].contains("0x6E"));
    assert_eq!(
        external_losses_for_edit(&document, &RepeatedWarnings, None).unwrap(),
        [
            "dimension graphics retained with numerical rounding (position); first p5 (×2)",
            "dimension 0x6F graphics retained with numerical rounding (angle); first p5",
        ]
    );
}
