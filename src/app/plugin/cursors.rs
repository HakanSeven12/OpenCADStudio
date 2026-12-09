//! The opaque text a read answer travels with: page cursors (`OCSR1-`)
//! and dependents tokens (`OCST1-`) share one codec. The text carries the
//! JSON of its bound fields, hexadecimal, under a checksum prefix; the
//! checksum detects altered text, and the fields inside bind the text to
//! what it was made for — a cursor to its handle, collection, filters and
//! drawing revision, a token to its caller, document, root, closure and
//! revision. Neither is a secret: a plugin can construct text this host
//! accepts, and with it can at most start the same read at another
//! position or ask for the same revalidation — within the same limits,
//! which the host checks on every use.
//!
//! The prefix decides the kind: text of one kind is refused where the
//! other is expected, and altered text or text of no kind at all is
//! refused on the checksum. Multi-byte text never reaches a byte slice:
//! the hex layer accepts ASCII only.

use serde_json::Value;

/// The prefix of a page cursor, in the form `entity.page@1` and
/// `entity.list@1` serve it.
pub(crate) const CURSOR_PREFIX: &str = "OCSR1";

/// The prefix of a dependents token, in the form `entity.dependents@1`
/// answers it.
pub(crate) const TOKEN_PREFIX: &str = "OCST1";

/// The text a cursor travels as: the JSON of its fields, hexadecimal,
/// with a checksum prefix.
pub(crate) fn encode_cursor(cursor: &Value) -> String {
    encode_tagged(CURSOR_PREFIX, cursor)
}

/// The cursor behind cursor text, `Err` when the checksum does not match —
/// altered text, or text that is no cursor at all.
pub(crate) fn decode_cursor(text: &str) -> Result<Value, ()> {
    decode_tagged(CURSOR_PREFIX, text)
}

/// The text `value` travels as under `prefix`: the JSON of its fields,
/// hexadecimal, with a checksum prefix. The checksum is not a seal — a
/// plugin can construct a valid text — the binding fields inside make a
/// stale one a `Conflict` at use, and the caps still hold on every use.
pub(crate) fn encode_tagged(prefix: &str, value: &Value) -> String {
    let text = serde_json::to_string(value).unwrap_or_default();
    format!(
        "{prefix}-{:016x}-{}",
        fnv1a64(text.as_bytes()),
        hex_encode(text.as_bytes())
    )
}

/// The value behind tagged text of `prefix`, `Err` when the checksum does
/// not match, the prefix is another kind's, or the text is not tagged text
/// at all.
pub(crate) fn decode_tagged(prefix: &str, text: &str) -> Result<Value, ()> {
    let rest = text
        .strip_prefix(prefix)
        .ok_or(())?
        .strip_prefix('-')
        .ok_or(())?;
    let (checksum, hex) = rest.split_once('-').ok_or(())?;
    let bytes = hex_decode(hex).ok_or(())?;
    if format!("{:016x}", fnv1a64(&bytes)) != checksum {
        return Err(());
    }
    serde_json::from_slice(&bytes).map_err(|_| ())
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    // Byte slicing below needs ASCII: a plugin's cursor text with a
    // multi-byte character would otherwise split it and panic the host.
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

/// FNV-1a over bytes: the short hash the codec's checksum and the
/// dependents closure fingerprint use. It detects an altered text; the
/// binding fields inside make a stale one a `Conflict`. Unkeyed, so it is
/// a checksum, not a seal: a plugin can construct a valid text, and with
/// it can at most start the same read at another position, within the
/// same limits.
pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The codec is the cursor's: a roundtrip decodes, one flipped
    /// character refuses, text of the other prefix and no prefix at all
    /// are refused, and multi-byte text is refused whole.
    #[test]
    fn the_codec_round_trips_and_refuses_other_kinds_and_altered_text() {
        let value = json!({ "h": 66u64, "r": 12u64, "o": 50u64 });
        let cursor = encode_tagged(CURSOR_PREFIX, &value);
        let token = encode_tagged(TOKEN_PREFIX, &value);
        assert!(cursor.starts_with("OCSR1-"));
        assert!(token.starts_with("OCST1-"));
        assert_eq!(decode_tagged(CURSOR_PREFIX, &cursor).unwrap(), value);
        assert_eq!(decode_tagged(TOKEN_PREFIX, &token).unwrap(), value);
        // A token is no cursor and a cursor is no token.
        assert!(decode_tagged(TOKEN_PREFIX, &cursor).is_err());
        assert!(decode_tagged(CURSOR_PREFIX, &token).is_err());
        assert!(decode_cursor(&token).is_err());
        // Altered text refuses on the checksum.
        let mut altered = cursor.clone();
        let at = altered.rfind('-').unwrap() + 1;
        altered.replace_range(
            at..at + 1,
            if altered[at..].starts_with('0') {
                "1"
            } else {
                "0"
            },
        );
        assert!(altered != cursor);
        assert!(decode_tagged(CURSOR_PREFIX, &altered).is_err());
        assert!(decode_tagged(CURSOR_PREFIX, "not-a-cursor").is_err());
        assert!(decode_tagged(CURSOR_PREFIX, "OCSR1-nodash").is_err());
        // Multi-byte text never reaches a byte slice.
        assert!(decode_cursor("OCSR1-0000000000000000-a\u{e9}b").is_err());
        assert!(decode_tagged(TOKEN_PREFIX, "OCST1-0000000000000000-\u{1f680}").is_err());
    }
}
