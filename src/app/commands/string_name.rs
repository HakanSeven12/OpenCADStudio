//! The string name a line carries. Survey and civil packages name each
//! string (a kerb lip, an edge of seal) apart from its layer, and write
//! that name into a DXF as extended data: one text value under an
//! application named `...Name`. IMPORT12DA stores a 12da string's name
//! the same way, so Properties and MCEXPORT read both alike.

use document::xdata::{ExtendedData, XDataValue};

/// The application IMPORT12DA writes names under.
pub(in crate::app) const APP: &str = "StringName";

/// The record holding the string name: its application and the name.
pub(in crate::app) fn record(data: &ExtendedData) -> Option<(&str, &str)> {
    data.records().iter().find_map(|r| {
        let [XDataValue::String(name)] = r.values.as_slice() else { return None };
        let named = r.application_name.to_ascii_lowercase().ends_with("name");
        (named && !name.trim().is_empty()).then_some((r.application_name.as_str(), name.trim()))
    })
}

/// The string name, if the line carries one.
pub(in crate::app) fn of(data: &ExtendedData) -> Option<&str> {
    record(data).map(|r| r.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::xdata::ExtendedDataRecord;

    fn data(app: &str, values: Vec<XDataValue>) -> ExtendedData {
        let mut d = ExtendedData::default();
        let mut r = ExtendedDataRecord::new(app);
        r.values = values;
        d.add_record(r);
        d
    }

    #[test]
    fn one_text_value_under_a_name_application_is_the_string_name() {
        let text = |s: &str| vec![XDataValue::String(s.into())];
        assert_eq!(of(&data("SomeVendorName", text("ES10"))), Some("ES10"));
        assert_eq!(of(&data(APP, text(" KB01 "))), Some("KB01"));
        assert_eq!(of(&data("ACAD", text("ES10"))), None);
        assert_eq!(of(&data(APP, text(""))), None);
        assert_eq!(of(&data(APP, vec![XDataValue::String("a".into()), XDataValue::String("b".into())])), None);
    }
}
