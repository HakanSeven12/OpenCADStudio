use super::write_file_atomic;

#[test]
fn write_file_atomic_creates_and_replaces_without_temp_residue() {
    let root = std::env::temp_dir().join(format!("ocs-atomic-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let missing = root.join("missing").join("nope.bin");
    assert!(write_file_atomic(&missing, b"x").is_err());
    assert!(!root.join("missing").exists());
    let target = root.join("nested").join("data.bin");
    std::fs::create_dir_all(target.parent().unwrap()).expect("create test parent dir");
    write_file_atomic(&target, b"first").expect("initial atomic write");
    assert_eq!(std::fs::read(&target).unwrap(), b"first");
    write_file_atomic(&target, b"second").expect("overwrite atomic write");
    assert_eq!(std::fs::read(&target).unwrap(), b"second");
    let entries: Vec<_> = std::fs::read_dir(target.parent().unwrap())
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["data.bin".to_string()]);
    let _ = std::fs::remove_dir_all(&root);
}
