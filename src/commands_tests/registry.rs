use crate::command::*;
use crate::scene::model::hatch_model::HatchModel;
use crate::scene::model::wire_model::WireModel;
use crate::scene::Scene;
use document::{EntityType, Handle};
use glam::DVec3;

#[test]
fn default_block_alias_targets_are_registered() {
    let names = all_registered_command_names();
    for target in ["-BLOCK", "-WBLOCK", "-ATTEDIT"] {
        assert!(
            names.contains(&target),
            "{target} must validate in ALIASEDIT"
        );
    }
    // Every command the shipped alias file points at validates too (#2452).
    let unknown: Vec<&str> = include_str!("../../assets/ocad.pgp")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with(';'))
        .filter_map(|line| line.split_once(','))
        .filter_map(|(_, target)| target.trim().strip_prefix('*'))
        .filter(|target| !names.iter().any(|name| name.eq_ignore_ascii_case(target)))
        .collect();
    assert!(
        unknown.is_empty(),
        "alias targets missing from the registry: {unknown:?}"
    );
}
