//! The command names of the geometric constraints, for autocomplete.

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &[
        "GCHORIZONTAL",
        "VCONSTRAINT",
        "PCONSTRAINT",
        "QCONSTRAINT",
        "GCPERPENDICULAR",
        "ECONSTRAINT",
        "GCEQUAL",
        "TCONSTRAINT",
        "GCCONCENTRIC",
        "NRCONSTRAINT",
        "LCONSTRAINT",
        "FXCONSTRAINT",
        "GCFIX",
        "SYCONSTRAINT",
        "GCPARALLEL",
        "GCCOLLINEAR",
        "GCTANGENT",
        "GCSYMMETRIC",
    ]
});
