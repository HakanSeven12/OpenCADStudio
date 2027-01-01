use super::{save_as_version, windows_replace_error_is_file_in_use};

/// A recovery copy (`.sv$`) and a backup (`.bak`) with a cut end or a
/// changed byte give a drawing or an error, not a panic.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn damaged_recovery_copies_open_without_a_panic() {
    let folder = std::env::temp_dir().join(format!("ocs-damaged-copy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut doc = document::Document::new();
    let _ = doc.add_entity(document::EntityType::Line(
        document::entities::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(10.0, 5.0, 0.0),
        ),
    ));
    let mut cases = 0;
    for (drawing, copy) in [("plan.dxf", "plan.sv$"), ("plan.dwg", "plan.bak")] {
        let drawing = folder.join(drawing);
        save_as_version(&doc, &drawing, document::DxfVersion::AC1032).unwrap();
        let bytes = std::fs::read(&drawing).unwrap();
        let copy = folder.join(copy);
        std::fs::write(&copy, &bytes).unwrap();
        assert!(super::load_file(&copy).is_ok(), "the whole copy opens");
        let mut check = |damaged: &[u8]| {
            cases += 1;
            std::fs::write(&copy, damaged).unwrap();
            let _ = super::load_file(&copy);
        };
        let step = bytes.len() / 150;
        for end in (0..bytes.len()).step_by(step) {
            check(&bytes[..end]);
        }
        let mut damaged = bytes.clone();
        for at in (0..bytes.len()).step_by(step) {
            for value in [0x00, 0xFF, bytes[at] ^ 0x80] {
                damaged[at] = value;
                check(&damaged);
            }
            damaged[at] = bytes[at];
        }
    }
    assert!(cases > 1_000, "{cases} damaged copies");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn issue_498_recognizes_windows_file_sharing_errors() {
    assert!(windows_replace_error_is_file_in_use(Some(32)));
    assert!(windows_replace_error_is_file_in_use(Some(33)));
    assert!(!windows_replace_error_is_file_in_use(Some(5)));
    assert!(!windows_replace_error_is_file_in_use(None));
}

#[test]
fn unsupported_output_extension_is_rejected_before_write() {
    let path = std::env::temp_dir().join(format!(
        "ocs_unsupported_export_{}_{}.pdf",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    let error = save_as_version(
        &document::Document::new(),
        &path,
        document::DxfVersion::AC1032,
    )
    .unwrap_err();

    assert_eq!(
        error,
        "unsupported output format .pdf; supported formats: .dwg, .dxf, .dwt, .dws"
    );
    assert!(!path.exists(), "unsupported export created an output file");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn external_change_prevents_atomic_replace() {
    let path = std::env::temp_dir().join(format!(
        "ocs_external_change_{}_{}.dwg",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&path, b"old").unwrap();
    let expected = super::edit_lock::FileFingerprint::capture(&path).unwrap();
    std::fs::write(&path, b"new").unwrap();

    let error = super::save_owned_as_version_atomic(
        document::Document::new(),
        &path,
        crate::io::SaveRequest {
            version: document::DxfVersion::AC1032,
            backup: false,
            allow_loss: false,
            require_new_destination: false,
            ifccad_session: None,
        },
        Some(expected),
        None,
        None,
    )
    .unwrap_err();

    assert!(error.externally_modified);
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    let _ = std::fs::remove_file(path);
}

/// A save with backup into `folder`, which holds the drawing `name`.
#[cfg(not(target_arch = "wasm32"))]
fn save_over(
    folder: &std::path::Path,
    name: &str,
    expected: Option<super::edit_lock::FileFingerprint>,
) -> Result<(), super::SaveFailure> {
    let version = document::DxfVersion::AC1032;
    save(document::Document::new(), &folder.join(name), version, true, expected)
}

#[cfg(not(target_arch = "wasm32"))]
fn save(
    doc: document::Document,
    path: &std::path::Path,
    version: document::DxfVersion,
    backup: bool,
    expected: Option<super::edit_lock::FileFingerprint>,
) -> Result<(), super::SaveFailure> {
    // IFCCAD cannot carry the annotation scale of an empty drawing.
    let allow_loss = true;
    super::save_owned_as_version_atomic(
        doc,
        path,
        crate::io::SaveRequest {
            version,
            backup,
            allow_loss,
            require_new_destination: false,
            ifccad_session: None,
        },
        expected,
        None,
        None,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn names_in(folder: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

thread_local! {
    static REFUSED: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// Stands in for a network drive that took every write of a file with
/// `REFUSED` in its name, and at the end keeps half of it.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn refuse_late(file: &std::fs::File, path: &std::path::Path) -> std::io::Result<()> {
    match REFUSED.get() {
        Some(part) if path.to_string_lossy().contains(part) => {
            file.set_len(file.metadata()?.len() / 2)?;
            Err(std::io::ErrorKind::StorageFull.into())
        }
        _ => Ok(()),
    }
}

/// A drive that refuses a file only once all of it is written: the drawing
/// and its previous backup both stay whole.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_save_refused_at_the_end_keeps_the_drawing_and_its_backup() {
    for name in ["plan.dwg", "plan.dxf", "plan.ifcx", "plan.sv$"] {
        let folder = tempfile::tempdir().unwrap();
        let read = |name| std::fs::read(folder.path().join(name)).unwrap();
        std::fs::write(folder.path().join(name), b"the drawing").unwrap();
        std::fs::write(folder.path().join("plan.bak"), b"the backup").unwrap();

        REFUSED.set(Some(".ocs-save-"));
        let error = save_over(folder.path(), name, None).expect_err(name);
        assert_eq!(error.message, "the drawing is not saved: no storage space", "{name}");
        assert_eq!(read(name), b"the drawing", "{name}");
        assert_eq!(read("plan.bak"), b"the backup", "{name}");
        assert_eq!(names_in(folder.path()), ["plan.bak", name]);

        REFUSED.set(Some(".ocs-backup-"));
        save_over(folder.path(), name, None).expect(name);
        assert_ne!(read(name), b"the drawing", "{name}");
        assert_eq!(read("plan.bak"), b"the backup", "{name}");

        REFUSED.set(None);
        let saved = read(name);
        save_over(folder.path(), name, None).expect(name);
        assert_eq!(read("plan.bak"), saved, "{name}");
        assert_eq!(names_in(folder.path()), ["plan.bak", name]);
    }
}

/// The last bytes of a save do not fit on the disk: the save says so and
/// the drawing on the disk stays as it was. A limit on the file size stands
/// in for the full disk; it holds for a whole process, so the save runs in
/// one of its own.
#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_keeps_the_drawing_and_is_an_error() {
    use document::DxfVersion::{AC1009, AC1015, AC1032};
    const DRAWING: &str = "OCS_TEST_DRAWING_ON_A_FULL_DISK";
    let save_lines = |path: &std::path::Path, version| {
        let mut doc = document::Document::new();
        for i in 0..400 {
            let line = document::entities::Line::from_coords(i as f64, 0., 0., 0.5, 1., 0.);
            doc.add_entity(document::EntityType::Line(line)).unwrap();
        }
        save(doc, path, version, false, None)
    };
    let cases = [
        ("r12.dwg", AC1009),
        ("r2000.dwg", AC1015),
        ("r2018.dwg", AC1032),
        ("r2018.dxf", AC1032),
        ("r2018.ifcx", AC1032),
    ];
    if let Some(path) = std::env::var_os(DRAWING).map(std::path::PathBuf::from) {
        let (_, version) = cases.into_iter().find(|(name, _)| path.ends_with(name)).unwrap();
        let error = save_lines(&path, version)
            .expect_err("a file without its last bytes counted as saved");
        eprintln!("{}", error.message);
        return;
    }
    for (name, version) in cases {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(name);
        save_lines(&path, version).unwrap();
        let blocks = (std::fs::metadata(&path).unwrap().len() - 1) / 512;
        std::fs::write(&path, b"the drawing before the save").unwrap();

        let output = std::process::Command::new("sh")
            .args(["-c", "trap '' XFSZ; ulimit -f \"$0\"; exec \"$@\""])
            .arg(blocks.to_string())
            .arg(std::env::current_exe().unwrap())
            .args(["a_full_disk_keeps_the_drawing_and_is_an_error", "--nocapture"])
            .env(DRAWING, &path)
            .output()
            .unwrap();

        let said = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{name}: {said}");
        assert!(said.contains("the drawing is not saved: "), "{name}: {said}");
        assert!(said.contains("File too large"), "{name}: {said}");
        assert_eq!(std::fs::read(&path).unwrap(), b"the drawing before the save", "{name}");
        assert_eq!(names_in(folder.path()), [name]);
    }
}

/// The check before the replace fails: the drawing stays as it was, and
/// the folder has no temporary file and no backup.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_save_refused_before_the_replace_leaves_only_the_drawing() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("plan.dwg");
    std::fs::write(&path, b"old").unwrap();
    let expected = super::edit_lock::FileFingerprint::capture(&path).unwrap();
    std::fs::write(&path, b"changed by another program").unwrap();

    let error = save_over(folder.path(), "plan.dwg", Some(expected)).unwrap_err();

    assert!(error.externally_modified);
    assert_eq!(std::fs::read(&path).unwrap(), b"changed by another program");
    assert_eq!(names_in(folder.path()), ["plan.dwg"]);
}

/// The replace fails, because the name of the drawing is a folder with a
/// file in it: the folder stays as it was, and no temporary file stays.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_save_whose_replace_fails_leaves_no_temporary_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("plan.dwg");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("kept.txt"), b"kept").unwrap();

    let error = save_over(folder.path(), "plan.dwg", None).unwrap_err();

    assert!(!error.externally_modified);
    assert!(error.message.starts_with("replace "), "{}", error.message);
    assert_eq!(std::fs::read(path.join("kept.txt")).unwrap(), b"kept");
    assert_eq!(names_in(folder.path()), ["plan.dwg"]);
}

/// The write fails, because the folder refuses a new file: the drawing
/// stays as it was.
#[cfg(unix)]
#[test]
fn a_save_whose_write_fails_leaves_the_drawing() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("plan.dwg");
    std::fs::write(&path, b"old").unwrap();
    let read_only = std::fs::Permissions::from_mode(0o555);
    std::fs::set_permissions(folder.path(), read_only).unwrap();
    if std::fs::write(folder.path().join("probe"), b"").is_ok() {
        // This user (root) can write to a read-only folder.
        let _ = std::fs::remove_file(folder.path().join("probe"));
        return;
    }

    let result = save_over(folder.path(), "plan.dwg", None);

    std::fs::set_permissions(folder.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(result.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    assert_eq!(names_in(folder.path()), ["plan.dwg"]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn external_path_replacement_prevents_atomic_replace() {
    let path = std::env::temp_dir().join(format!(
        "ocs_external_replace_{}_{}.dwg",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let replacement = path.with_extension("replacement.dwg");
    std::fs::write(&path, b"old").unwrap();
    let expected = super::edit_lock::FileFingerprint::capture(&path).unwrap();
    let reader = std::fs::File::open(&path).unwrap();
    std::fs::write(&replacement, b"new").unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::rename(&replacement, &path).unwrap();

    let error = super::save_owned_as_version_atomic(
        document::Document::new(),
        &path,
        crate::io::SaveRequest {
            version: document::DxfVersion::AC1032,
            backup: false,
            allow_loss: false,
            require_new_destination: false,
            ifccad_session: None,
        },
        Some(expected),
        Some(reader),
        None,
    )
    .unwrap_err();

    assert!(error.externally_modified);
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    let _ = std::fs::remove_file(path);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn create_only_save_refuses_even_a_matching_destination_fingerprint() {
    let path = std::env::temp_dir().join(format!(
        "ocs_create_only_{}_{}.dxf",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    // The destination appeared before verification captured its baseline.
    // A matching fingerprint must not grant permission to replace it.
    std::fs::write(&path, b"another application's drawing").unwrap();
    let observed = super::edit_lock::FileFingerprint::capture(&path).unwrap();
    let error = super::save_owned_as_version_atomic(
        document::Document::new(),
        &path,
        crate::io::SaveRequest {
            version: document::DxfVersion::AC1032,
            backup: true,
            allow_loss: false,
            require_new_destination: true,
            ifccad_session: None,
        },
        Some(observed),
        None,
        None,
    )
    .unwrap_err();
    assert!(error.externally_modified);
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"another application's drawing"
    );
    assert!(!path.with_extension("bak").exists());
    let _ = std::fs::remove_file(path);
}

/// A save that the system stopped leaves its temporary file beside the
/// drawing. The next save of the drawing removes such a file when
/// nothing has written to it for an hour, and no other file.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_save_removes_the_temporary_files_of_stopped_saves() {
    let folder = tempfile::tempdir().unwrap();
    let now = std::time::SystemTime::now();
    let minutes = |count: u64| now - std::time::Duration::from_secs(count * 60);
    let file = |name: &str, modified: std::time::SystemTime| {
        let path = folder.path().join(name);
        std::fs::write(&path, b"part of a drawing").unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(modified).unwrap();
    };
    // Removed: the files of two stopped saves.
    file(".plan.ocs-save-4242-1.dwg", minutes(120));
    file(".plan.ocs-save-17-305.dwg", minutes(61));
    // Kept: a save that can still run, another drawing, other names.
    file(".plan.ocs-save-4242-2.dwg", minutes(50));
    file(".other.ocs-save-4242-1.dwg", minutes(120));
    file(".plan.ocs-save-4242-1.dxf", minutes(120));
    file(".plan.ocs-save-4242-1.dwg.bak", minutes(120));
    file(".plan.ocs-save-4242.dwg", minutes(120));
    file(".plan.ocs-save-x-1.dwg", minutes(120));
    file("plan.ocs-save-4242-1.dwg", minutes(120));

    save_over(folder.path(), "plan.dwg", None).unwrap();

    assert_eq!(
        names_in(folder.path()),
        [
            ".other.ocs-save-4242-1.dwg",
            ".plan.ocs-save-4242-1.dwg.bak",
            ".plan.ocs-save-4242-1.dxf",
            ".plan.ocs-save-4242-2.dwg",
            ".plan.ocs-save-4242.dwg",
            ".plan.ocs-save-x-1.dwg",
            "plan.dwg",
            "plan.ocs-save-4242-1.dwg",
        ]
    );
}

/// A bare file name is in the current folder: a path typed at SAVEAS
/// can be one.
#[test]
fn the_folder_of_a_bare_file_name_is_the_current_folder() {
    let folder = std::path::Path::new("drawings");
    assert_eq!(super::save_folder(&folder.join("plan.dwg")), folder);
    assert_eq!(
        super::save_folder(std::path::Path::new("plan.dwg")),
        std::path::Path::new(".")
    );
}

/// The extension says what a file holds, also for a drawing that was never
/// read from a DWG. Only a name that says nothing leaves it to the drawing.
#[test]
fn the_extension_says_whether_a_drawing_is_dxf() {
    let new = document::Document::new();
    assert!(new.dwg_source_version.is_none());
    for (name, dxf) in [
        ("a.dwg", false),
        ("a.dwt", false),
        ("a.DWT", false),
        ("a.dws", false),
        ("a.dxf", true),
        ("a.bak", true),
    ] {
        let path = std::path::Path::new(name);
        assert_eq!(super::source_is_dxf(Some(path), &new), dxf, "{name}");
    }
    assert!(super::source_is_dxf(None, &new));
}
