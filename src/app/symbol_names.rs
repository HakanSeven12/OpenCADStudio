//! What the records of a symbol table may be called. The command line asks for it
//! on the web too, where there is no plugin host.

/// The name of a layer, by the rules of [`validated_symbol_name`].
pub(in crate::app) fn validated_layer_name(raw: &str) -> Result<String, String> {
    validated_symbol_name(raw, "a layer name")
}

/// A name a symbol table may hold (layers, styles): 1-255 characters, none of
/// `<>/\":;?*|=` or a backquote, and no control characters.
pub(in crate::app) fn validated_symbol_name(raw: &str, what: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(format!("{what} cannot be empty"));
    }
    if name.chars().count() > 255 {
        return Err(format!("{what} is limited to 255 characters"));
    }
    if let Some(bad) = name
        .chars()
        .find(|c| "<>/\\\":;?*|=`".contains(*c) || c.is_control())
    {
        return Err(format!("{what} cannot contain {bad:?}"));
    }
    Ok(name.to_owned())
}
