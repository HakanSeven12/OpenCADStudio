//! The name of a wire: the handle of its entity, or a short text.

/// A wire's name: almost always an entity handle in decimal, held inline so a
/// wire set of 100k objects is copied without 100k string allocations. A name
/// longer than the inline room (a synthetic one) is shared instead. Compares,
/// hashes and reads as the `str` it holds.
#[derive(Clone)]
pub enum WireName {
    Inline(u8, [u8; WIRE_NAME_INLINE]),
    Shared(std::sync::Arc<str>),
}

const WIRE_NAME_INLINE: usize = 22;

impl WireName {
    /// Bytes held apart from the wire itself: none when inline.
    pub fn heap_bytes(&self) -> usize {
        match self {
            Self::Inline(..) => 0,
            Self::Shared(text) => text.len(),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            // Built only from a whole `str` of at most `WIRE_NAME_INLINE` bytes.
            Self::Inline(len, bytes) => std::str::from_utf8(&bytes[..usize::from(*len)]).unwrap_or_default(),
            Self::Shared(text) => text,
        }
    }

    /// `prefix` + this name, built directly in the inline representation
    /// when it fits — no intermediate heap `String` (the preview-transform
    /// path pays one per wire per pointer move otherwise).
    pub fn prefixed(&self, prefix: &str) -> Self {
        let text = self.as_str();
        let total = prefix.len() + text.len();
        if total <= WIRE_NAME_INLINE {
            let mut bytes = [0; WIRE_NAME_INLINE];
            bytes[..prefix.len()].copy_from_slice(prefix.as_bytes());
            bytes[prefix.len()..total].copy_from_slice(text.as_bytes());
            Self::Inline(total as u8, bytes)
        } else {
            format!("{prefix}{text}").into()
        }
    }

    /// Format a decimal handle value directly into the inline representation
    /// with zero heap allocation (`u64::MAX` is 20 digits <= `WIRE_NAME_INLINE`).
    pub fn from_u64(mut value: u64) -> Self {
        let mut rev = [0u8; WIRE_NAME_INLINE];
        let mut len = 0usize;
        loop {
            rev[len] = b'0' + (value % 10) as u8;
            len += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        let mut bytes = [0u8; WIRE_NAME_INLINE];
        for i in 0..len {
            bytes[i] = rev[len - 1 - i];
        }
        Self::Inline(len as u8, bytes)
    }

    pub fn from_handle(handle: document::Handle) -> Self {
        Self::from_u64(handle.value())
    }
}

impl From<document::Handle> for WireName {
    fn from(handle: document::Handle) -> Self {
        Self::from_handle(handle)
    }
}

impl Default for WireName {
    fn default() -> Self {
        Self::Inline(0, [0; WIRE_NAME_INLINE])
    }
}

impl From<&str> for WireName {
    fn from(text: &str) -> Self {
        if text.len() <= WIRE_NAME_INLINE {
            let mut bytes = [0; WIRE_NAME_INLINE];
            bytes[..text.len()].copy_from_slice(text.as_bytes());
            Self::Inline(text.len() as u8, bytes)
        } else {
            Self::Shared(text.into())
        }
    }
}

impl From<String> for WireName {
    fn from(text: String) -> Self {
        text.as_str().into()
    }
}

impl From<&String> for WireName {
    fn from(text: &String) -> Self {
        text.as_str().into()
    }
}

impl std::ops::Deref for WireName {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for WireName {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::borrow::Borrow<str> for WireName {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl PartialEq for WireName {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for WireName {}

impl PartialEq<str> for WireName {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for WireName {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for WireName {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}

impl PartialEq<WireName> for str {
    fn eq(&self, other: &WireName) -> bool {
        self == other.as_str()
    }
}

impl PartialEq<WireName> for &str {
    fn eq(&self, other: &WireName) -> bool {
        *self == other.as_str()
    }
}

impl PartialEq<WireName> for String {
    fn eq(&self, other: &WireName) -> bool {
        self.as_str() == other.as_str()
    }
}

impl std::hash::Hash for WireName {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl PartialOrd for WireName {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for WireName {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl std::fmt::Display for WireName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::fmt::Debug for WireName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), f)
    }
}
