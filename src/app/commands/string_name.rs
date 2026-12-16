//! The string name a line carries. Survey and civil packages name each
//! string (a kerb lip, an edge of seal) apart from its layer, and write
//! that name into a DXF as extended data: one text value under an
//! application named `...Name`; Properties and MCEXPORT read it.

use document::xdata::{ExtendedData, XDataValue};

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
        assert_eq!(of(&data("StringName", text(" KB01 "))), Some("KB01"));
        assert_eq!(of(&data("ACAD", text("ES10"))), None);
        assert_eq!(of(&data("StringName", text(""))), None);
        assert_eq!(of(&data("StringName", vec![XDataValue::String("a".into()), XDataValue::String("b".into())])), None);
    }
}
