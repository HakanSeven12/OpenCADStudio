// The MCP front door reports the build it belongs to in its bridge stamp.
// Cargo passes `cargo:rustc-env` only to the package being built, so the
// revision and profile are derived here the way the application's build
// script derives them. The display version comes from `ocs_base`.

use std::path::{Path, PathBuf};

fn main() {
    watch_git_inputs();
    let revision =
        git_output(&["rev-parse", "--short=12", "HEAD"]).unwrap_or_else(|| "unknown".to_string());
    // diff-index exits 1 for differences and 128 when there is no repository,
    // so only a real difference marks the build dirty.
    let dirty = std::process::Command::new("git")
        .args(["diff-index", "--quiet", "HEAD", "--"])
        .status()
        .ok()
        .is_some_and(|status| status.code() == Some(1));
    let revision = if dirty {
        format!("{revision}-dirty")
    } else {
        revision
    };
    println!("cargo:rustc-env=OCS_GIT_REV={revision}");
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "unknown".to_string());
    println!("cargo:rustc-env=OCS_BUILD_PROFILE={profile}");
}

fn watch_git_inputs() {
    // Source archives have no Git metadata. Avoid Cargo's fallback scan of
    // the entire package, without watching a nonexistent `.git/HEAD`.
    println!("cargo:rerun-if-changed=build.rs");
    let Some(head_path) = git_output(&["rev-parse", "--git-path", "HEAD"]) else {
        return;
    };
    println!("cargo:rerun-if-changed={head_path}");
    let Ok(head) = std::fs::read_to_string(&head_path) else {
        return;
    };
    let Some(reference) = head.trim().strip_prefix("ref: ") else {
        return;
    };
    let Some(reference_path) = git_output(&["rev-parse", "--git-path", reference]) else {
        return;
    };
    let mut reference_path = PathBuf::from(reference_path);
    if !reference_path.exists() {
        if let Some(packed) = git_output(&["rev-parse", "--git-path", "packed-refs"]) {
            if Path::new(&packed).exists() {
                println!("cargo:rerun-if-changed={packed}");
            }
        }
        // A new commit can create a loose ref without changing packed-refs.
        // Watch its nearest existing parent until the loose ref exists.
        while !reference_path.exists() {
            if !reference_path.pop() {
                return;
            }
        }
    }
    // Do not watch the index: `git status` can rewrite it without a change.
    println!("cargo:rerun-if-changed={}", reference_path.display());
}

/// Runs `git` with `args` and returns trimmed stdout, or `None` when git is
/// missing, fails (no repository, unknown tag), or prints nothing.
fn git_output(args: &[&str]) -> Option<String> {
    std::process::Command::new("git")
        .args(args)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}
