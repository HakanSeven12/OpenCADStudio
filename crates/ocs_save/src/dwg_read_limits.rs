//! Decompression budget for DWG reads.
//!
//! acadrust caps each compressed section at 1 GiB but leaves the total for one
//! read unbounded unless `DwgReadOptions::max_decompressed_bytes` is set, so a
//! small file whose sections each declare a large output size could make one
//! read allocate many gigabytes. Every reader that opens a drawing from disk,
//! an xref or the browser worker builds its options here so the cap is the
//! same everywhere.
//!
//! The budget scales with the file: real drawings expand a few times their
//! compressed size, so 64x leaves a wide margin for large files, and the
//! 512 MiB floor keeps small files from failing on headroom alone.

use document::{DwgReadOptions, DxfError};

/// Smallest decompression budget, whatever the file size.
pub const DWG_DECOMPRESSED_MIN_BYTES: u64 = 512 << 20;

/// Budget per byte of the source file.
pub const DWG_DECOMPRESSED_RATIO: u64 = 64;

/// Total decompressed bytes one read of a `file_len`-byte DWG may allocate.
pub fn dwg_decompressed_budget(file_len: u64) -> usize {
    let budget = file_len
        .saturating_mul(DWG_DECOMPRESSED_RATIO)
        .max(DWG_DECOMPRESSED_MIN_BYTES);
    usize::try_from(budget).unwrap_or(usize::MAX)
}

/// Read options for a `file_len`-byte DWG, strict or failsafe, with the
/// decompression budget set.
///
/// The solid reference point is deferred: acadrust then skips its eager
/// full ACIS-SAB parse at read time (measured at 14–31% of per-file read CPU
/// on XREF-heavy drawings) and derives `point_of_reference` on demand from
/// the stored blob instead. Extents never need the parse —
/// `Solid3D::bounding_box` walks the stored DWG wireframe — and moves and
/// transforms derive the point first, so geometry is unaffected.
pub fn dwg_read_options(failsafe: bool, file_len: u64) -> DwgReadOptions {
    let options = if failsafe {
        DwgReadOptions::failsafe()
    } else {
        DwgReadOptions::default()
    };
    options
        .with_max_decompressed_bytes(dwg_decompressed_budget(file_len))
        .with_deferred_solid_reference_point()
}

/// Whether `error` is acadrust refusing a read that would exceed
/// `max_decompressed_bytes`. acadrust reports it as `InvalidFormat` with a
/// fixed message and no dedicated variant, so this matches that wording.
pub fn is_dwg_decompression_budget_error(error: &DxfError) -> bool {
    matches!(
        error,
        DxfError::InvalidFormat(message)
            if message.contains("decompressed bytes but only")
                && message.contains("max_decompressed_bytes")
    )
}

/// User-facing message for a read stopped by the decompression budget.
pub fn dwg_decompression_budget_message(file_len: u64) -> String {
    let limit_mb = dwg_decompressed_budget(file_len) as u64 >> 20;
    format!(
        "The drawing was not opened: its compressed data expands to more than \
         {limit_mb} MB, the safety limit for a file of this size. The file may \
         be damaged or built to exhaust memory."
    )
}

/// Replace a decompression-budget error with the user-facing message and pass
/// every other reader error through as text.
pub fn dwg_read_error_message(error: &DxfError, file_len: u64) -> String {
    if is_dwg_decompression_budget_error(error) {
        dwg_decompression_budget_message(file_len)
    } else {
        error.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_has_a_floor_and_scales_with_file_size() {
        assert_eq!(dwg_decompressed_budget(0), 512 << 20);
        assert_eq!(dwg_decompressed_budget(1 << 20), 512 << 20);
        assert_eq!(dwg_decompressed_budget(8 << 20), 512 << 20);
        assert_eq!(dwg_decompressed_budget(16 << 20), 1 << 30);
        assert_eq!(dwg_decompressed_budget(u64::MAX), usize::MAX);
    }

    #[test]
    fn options_keep_failsafe_and_set_the_budget() {
        let strict = dwg_read_options(false, 1 << 20);
        assert!(!strict.failsafe);
        assert_eq!(strict.max_decompressed_bytes, Some(512 << 20));
        let failsafe = dwg_read_options(true, 32 << 20);
        assert!(failsafe.failsafe);
        assert_eq!(failsafe.max_decompressed_bytes, Some(2 << 30));
    }

    #[test]
    fn budget_errors_are_recognised_and_reworded() {
        let budget = DxfError::InvalidFormat(
            "AC18 section 'AcDb:AcDbObjects' needs 1073741824 decompressed bytes but only \
             536870912 of the 536870912-byte budget remains; raise or remove \
             DwgReadOptions.max_decompressed_bytes"
                .to_string(),
        );
        assert!(is_dwg_decompression_budget_error(&budget));
        let message = dwg_read_error_message(&budget, 1 << 20);
        assert!(message.contains("512 MB"), "{message}");
        assert!(!message.contains("DwgReadOptions"), "{message}");

        let other = DxfError::InvalidFormat("bad page map".to_string());
        assert!(!is_dwg_decompression_budget_error(&other));
        assert_eq!(dwg_read_error_message(&other, 1 << 20), other.to_string());
    }

    fn fixture(name: &str) -> Vec<u8> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(name);
        std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    #[test]
    fn real_drawings_read_within_the_budget() {
        for name in [
            "plot/page-setups-metric.dwg",
            "bricscad/visibility-states.dwg",
        ] {
            let bytes = fixture(name);
            let options = dwg_read_options(false, bytes.len() as u64);
            document::DwgReader::from_stream_with_options(std::io::Cursor::new(bytes), options)
                .read_with_stats()
                .unwrap_or_else(|error| panic!("{name}: {error}"));
        }
    }

    /// The matcher depends on acadrust's message text, so check it against an
    /// error the reader really produces.
    #[test]
    fn reader_budget_error_is_recognised() {
        for name in [
            "plot/page-setups-metric.dwg",
            "bricscad/visibility-states.dwg",
        ] {
            let bytes = fixture(name);
            let options = DwgReadOptions::default().with_max_decompressed_bytes(64);
            let error =
                document::DwgReader::from_stream_with_options(std::io::Cursor::new(bytes), options)
                    .read_with_stats()
                    .err()
                    .unwrap_or_else(|| panic!("{name}: a 64-byte budget should stop the read"));
            assert!(is_dwg_decompression_budget_error(&error), "{name}: {error}");
        }
    }
}
