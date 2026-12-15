//! Presentation-only grouping; the original conversion diagnostics stay intact.

use std::collections::HashMap;

// Diagnostics render CAD handles as complete hexadecimal tokens. Do not ignore
// decimal measurements, diagnostic codes or embedded strings such as 0x6G.
fn without_handle(message: &str, handle: Option<u64>) -> String {
    let Some(handle) = handle else {
        return message.to_owned();
    };
    let bytes = message.as_bytes();
    let mut result = String::new();
    let mut copied = 0;
    let mut cursor = 0;
    while cursor + 2 < bytes.len() {
        let boundary = |value: char| !value.is_alphanumeric() && value != '_';
        if bytes[cursor..].starts_with(b"0x")
            && (cursor == 0 || message[..cursor].chars().next_back().is_some_and(boundary))
        {
            let mut end = cursor + 2;
            while end < bytes.len() && bytes[end].is_ascii_hexdigit() {
                end += 1;
            }
            if end > cursor + 2
                && u64::from_str_radix(&message[cursor + 2..end], 16).ok() == Some(handle)
                && (end == bytes.len() || message[end..].chars().next().is_some_and(boundary))
            {
                result.push_str(&message[copied..cursor]);
                if result.ends_with(' ') {
                    result.pop();
                }
                copied = end;
                break;
            }
        }
        cursor += 1;
    }
    result.push_str(&message[copied..]);
    result.trim().to_owned()
}

/// Groups presentation text by cause and diagnostic owner, retaining occurrence counts.
/// The original structured converter diagnostics are not changed.
pub fn grouped_save_warnings<'a>(
    warnings: impl IntoIterator<Item = (Option<u64>, &'a str)>,
) -> Vec<String> {
    let mut indices = HashMap::new();
    let mut groups: Vec<(String, &str, usize)> = Vec::new();
    for (handle, message) in warnings {
        let key = without_handle(message, handle);
        if let Some(&index) = indices.get(&key) {
            let (_, _, count) = &mut groups[index];
            *count += 1;
        } else {
            indices.insert(key.clone(), groups.len());
            groups.push((key, message, 1));
        }
    }
    groups
        .into_iter()
        .map(|(key, original, count)| {
            if count == 1 {
                original.to_owned()
            } else {
                format!("{key} (×{count})")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_repeats_and_diagnostic_handle_only_differences_in_order() {
        let polyline = "classic POLYLINE source form and vertex IDs use a guarded supplement";
        let warnings = [
            (None, polyline),
            (
                Some(0x6D),
                "dimension 0x6D graphics retained with numerical rounding (position); first p5",
            ),
            (None, polyline),
            (
                Some(0x6E),
                "dimension 0x6E graphics retained with numerical rounding (position); first p5",
            ),
            (
                Some(0x6F),
                "dimension 0x6F graphics retained with numerical rounding (angle); first p5",
            ),
        ];
        assert_eq!(
            grouped_save_warnings(warnings),
            [
                format!("{polyline} (×2)"),
                "dimension graphics retained with numerical rounding (position); first p5 (×2)"
                    .into(),
                warnings[4].1.into(),
            ]
        );
        assert!(
            warnings[1].1.contains("0x6D"),
            "source diagnostics remain intact"
        );
    }

    #[test]
    fn preserves_different_values_references_and_unidentified_hexadecimal_text() {
        let warnings = [
            (Some(1), "entity 0x1: tolerance 0.001"),
            (Some(2), "entity 0x2: tolerance 0.01"),
            (Some(3), "entity 0x3: missing target 0x10"),
            (Some(4), "entity 0x4: missing target 0x11"),
            (None, "flags 0x10"),
            (None, "flags 0x11"),
            (Some(5), "flags 0x20"),
            (Some(6), "flags 0x21"),
        ];
        assert_eq!(
            grouped_save_warnings(warnings),
            warnings.map(|(_, text)| text.to_owned())
        );
        assert!(grouped_save_warnings([]).is_empty());
    }

    #[test]
    fn recognizes_only_complete_owner_handle_tokens_and_preserves_unicode() {
        assert_eq!(
            without_handle("entiteit 0xAbC: bron ontbreekt — café", Some(0xABC)),
            "entiteit: bron ontbreekt — café"
        );
        for value in [
            "code 0x6G",
            "word0x6D",
            "0x",
            "code 0x6D_suffix",
            "tolerance 0.001",
            "café0x6D",
            "0x6Dé",
        ] {
            assert_eq!(without_handle(value, Some(0x6D)), value);
        }
        assert_eq!(
            without_handle("entity 0x1 references 0x1", Some(1)),
            "entity references 0x1"
        );
        assert_eq!(
            grouped_save_warnings([
                (None, "ray rejected"),
                (None, "ray rejected"),
                (None, "xline rejected")
            ]),
            ["ray rejected (×2)", "xline rejected"]
        );
    }
}
