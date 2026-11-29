// The application's display version, read from the application manifest
// so crates below the application can name it (in HTTP user agents).

fn main() {
    let manifest = std::fs::read_to_string("../../Cargo.toml").expect("application manifest");
    println!("cargo:rerun-if-changed=../../Cargo.toml");
    let version = manifest
        .lines()
        .find_map(|l| l.strip_prefix("version = \""))
        .and_then(|v| v.strip_suffix('"'))
        .expect("application version");
    // Same display form as the application's build.rs: 2026.47.0 -> 2026.47.
    let parts: Vec<&str> = version.split('.').collect();
    let app_version = if parts.len() == 3 && parts[0].len() == 4 && parts[0].starts_with("20") {
        let week = parts[1].parse::<u32>().expect("week number");
        if parts[2] == "0" {
            format!("{}.{week:02}", parts[0])
        } else {
            format!("{}.{week:02}.{}", parts[0], parts[2])
        }
    } else {
        version.to_string()
    };
    println!("cargo:rustc-env=OCS_APP_VERSION={app_version}");
}
