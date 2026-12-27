//! The design as the short texts that the extended data of an object holds.

use super::{Design, VERSION};

/// The most characters the texts may have together: a DWG record keeps
/// 16,000 and refuses 20,000.
pub const MOST_CHARS: usize = 16_000;
/// The longest text a DXF file keeps in one piece, in bytes.
const PIECE: usize = 250;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    TooLong,
    Damaged,
    NewerVersion,
}

pub fn to_pieces(design: &Design) -> Result<Vec<String>, StoreError> {
    let text = serde_json::to_string(design).map_err(|_| StoreError::Damaged)?;
    if text.len() > MOST_CHARS {
        return Err(StoreError::TooLong);
    }
    let mut pieces = vec![String::new()];
    for c in text.chars() {
        if pieces
            .last()
            .is_some_and(|p| p.len() + c.len_utf8() > PIECE)
        {
            pieces.push(String::new());
        }
        if let Some(piece) = pieces.last_mut() {
            piece.push(c);
        }
    }
    Ok(pieces)
}

pub fn from_pieces<S: AsRef<str>>(pieces: &[S]) -> Result<Design, StoreError> {
    let text: String = pieces.iter().map(AsRef::as_ref).collect();
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| StoreError::Damaged)?;
    match value.get("version").and_then(serde_json::Value::as_u64) {
        Some(version) if version > u64::from(VERSION) => return Err(StoreError::NewerVersion),
        Some(_) => {}
        None => return Err(StoreError::Damaged),
    }
    let design: Design = serde_json::from_value(value).map_err(|_| StoreError::Damaged)?;
    // A library file can come from anywhere.
    design
        .is_sound()
        .then_some(design)
        .ok_or(StoreError::Damaged)
}
