//! A plugin process whose host is gone ends with an exit code, not an abort.
#![cfg(all(unix, feature = "host"))]

use std::io::pipe;
use std::process::Command;

use ocs_plugin_api::host::{BuiltinPlugin, HostApi};
use ocs_plugin_api::manifest::PluginManifest;
use ocs_plugin_api::ribbon::CadModule;

struct NeverMade;

impl BuiltinPlugin for NeverMade {
    fn manifest(&self) -> &'static PluginManifest {
        unreachable!()
    }
    fn ribbon(&self) -> Box<dyn CadModule> {
        unreachable!()
    }
    fn dispatch(&self, _host: &mut dyn HostApi, _cmd: &str) -> bool {
        unreachable!()
    }
}

ocs_plugin_api::export_plugin!(NeverMade);

const CHILD: &str = "OCS_TEST_HOST_GONE_CHILD";

#[test]
fn child() {
    if std::env::var_os(CHILD).is_some() {
        // SAFETY: a C string literal.
        std::process::exit(unsafe { ocs_plugin_run(c"no_such_host".as_ptr()) });
    }
}

#[test]
fn a_plugin_without_a_host_ends_with_an_exit_code() {
    let (nobody_reads, stderr) = pipe().unwrap();
    drop(nobody_reads);
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child", "--nocapture"])
        .env(CHILD, "1")
        .env("OCS_PLUGIN_TOKEN", "x")
        .stderr(stderr)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(1), "{status}");
}
