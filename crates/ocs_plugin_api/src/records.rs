//! The JSON form of application records, for schema validation (API v47).
//!
//! A plugin may declare a JSON Schema for each record app its manifest
//! names, through [`crate::host::BuiltinPlugin::declarations`]. The host
//! validates plugin writes of such a record against that schema, on the
//! paths that write application records on entities: the record write, a
//! single entity add, a single entity replace and the batched replaces. A
//! schema describes the record in the JSON form defined here, so the form
//! is part of the contract: a change to it is a change to every declared
//! schema.
//!
//! An application record on an entity ([`ExtendedDataRecord`]) is a JSON
//! array with one entry per value, in record order. A string value is a
//! string, a number value is a number, a point is an array of three numbers,
//! a handle is a string of its hexadecimal digits, and binary data is an
//! array of numbers. XRecords under dictionary paths carry no application
//! name, so no schema applies to them and they have no JSON form here.
//!
//! The host performs the conversion. A plugin can call the same function to
//! check a record before it sends it.

use document::xdata::{ExtendedDataRecord, XDataValue};
use document::Handle;
use serde_json::{Value, json};

fn handle_text(handle: &Handle) -> String {
    format!("{:X}", handle.value())
}

fn vector(v: &document::Vector3) -> Value {
    json!([v.x, v.y, v.z])
}

/// One value of an application record, in the JSON form of the record.
pub fn xdata_value_json(value: &XDataValue) -> Value {
    match value {
        XDataValue::String(text)
        | XDataValue::ControlString(text)
        | XDataValue::LayerName(text) => json!(text),
        XDataValue::BinaryData(bytes) => Value::Array(bytes.iter().map(|b| json!(b)).collect()),
        XDataValue::Handle(handle) => json!(handle_text(handle)),
        XDataValue::Point3D(v)
        | XDataValue::Position3D(v)
        | XDataValue::Displacement3D(v)
        | XDataValue::Direction3D(v) => vector(v),
        XDataValue::Real(n) | XDataValue::Distance(n) | XDataValue::ScaleFactor(n) => {
            json!(n)
        }
        XDataValue::Integer16(n) => json!(n),
        XDataValue::Integer32(n) => json!(n),
    }
}

/// An application record in its JSON form: an array with one entry per
/// value, in record order. The application name is not part of the form; it
/// selects the schema.
pub fn xdata_record_json(record: &ExtendedDataRecord) -> Value {
    Value::Array(record.values.iter().map(xdata_value_json).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::Vector3;

    #[test]
    fn record_form_is_an_array_of_values_in_order() {
        let mut record = ExtendedDataRecord::new("DEMO");
        record.values = vec![
            XDataValue::String("a road".to_owned()),
            XDataValue::Real(3.5),
            XDataValue::Point3D(Vector3::new(1.0, 2.0, 3.0)),
            XDataValue::Integer32(-7),
            XDataValue::Handle(Handle::new(48879)),
            XDataValue::BinaryData(vec![1, 255]),
        ];
        assert_eq!(
            xdata_record_json(&record),
            json!(["a road", 3.5, [1.0, 2.0, 3.0], -7, "BEEF", [1, 255]])
        );
    }
}
