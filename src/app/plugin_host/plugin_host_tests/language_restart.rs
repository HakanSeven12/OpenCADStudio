//! A plugin builds its labels in `OCS_LANGUAGE` when it starts, so a UI
//! language change starts the loaded plugins again. Under test every language
//! choice used here resolves to English, so the rest of the suite is not
//! affected.

use super::*;
use crate::app::Message;
use crate::ui::window::options::OptionsMsg;
use crate::ui::messages::PlatformMsg;

/// The test plugin named by `OCS_TEST_PLUGIN`, with the runner set up; `None`
/// skips the test.
fn test_plugin_path() -> Option<std::path::PathBuf> {
    // Process-spawning tests tolerate a busy machine.
    std::env::set_var("OCS_PLUGIN_CALL_TIMEOUT_SECS", "10");
    let path = std::path::PathBuf::from(std::env::var_os("OCS_TEST_PLUGIN")?);
    assert!(
        path.is_file(),
        "OCS_TEST_PLUGIN is not a file: {}",
        path.display()
    );
    let runner = std::path::PathBuf::from(
        std::env::var_os("OCS_PLUGIN_RUNNER_EXE")
            .unwrap_or_else(|| std::env::current_exe().unwrap().into_os_string()),
    );
    assert!(runner.is_file(), "runner not found: {}", runner.display());
    std::env::set_var("OCS_PLUGIN_RUNNER_EXE", &runner);
    Some(path)
}

/// The test plugin installed as a package in a scratch plugins folder and
/// approved in its `plugin.lock.json`, the way the Plugin Manager leaves an
/// installed plugin: a language-change restart checks the package and the
/// lock before it starts the plugin again. The folder is the plugins folder
/// (`OCS_PLUGINS_DIR`) until this is dropped.
struct InstalledPackage {
    root: std::path::PathBuf,
    previous: Option<std::ffi::OsString>,
}

impl InstalledPackage {
    fn new(id: &str, library: &std::path::Path, api_version: u32) -> Self {
        let root = std::env::temp_dir().join(format!(
            "ocs_language_restart_{}_{}",
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_dir_all(&root);
        let package = root.join(id);
        std::fs::create_dir_all(&package).expect("package folder");
        let file_name = library.file_name().expect("library file name");
        std::fs::copy(library, package.join(file_name)).expect("copy library");
        std::fs::write(
            package.join("plugin.toml"),
            format!(
                "[plugin]
id = \"{id}\"
name = \"{id}\"
version = \"0.1.0\"

[opencad]
api_version = {api_version}
library = \"{}\"
",
                file_name.to_string_lossy()
            ),
        )
        .expect("plugin.toml");
        let previous = std::env::var_os("OCS_PLUGINS_DIR");
        std::env::set_var("OCS_PLUGINS_DIR", &root);
        let plugin = crate::plugin::external::discover()
            .into_iter()
            .find(|plugin| plugin.id == id)
            .expect("the package is discovered");
        let sha256 =
            crate::plugin::external::sha256_file(&package.join(file_name)).expect("library digest");
        crate::plugin::external::approve_plugin_in_root(&root, &plugin, &sha256, None)
            .expect("approve the package");
        Self { root, previous }
    }
}

impl Drop for InstalledPackage {
    fn drop(&mut self) {
        match self.previous.take() {
            Some(previous) => std::env::set_var("OCS_PLUGINS_DIR", previous),
            None => std::env::remove_var("OCS_PLUGINS_DIR"),
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Load the test plugin into the app's plugin manager, as startup does, and
/// install it as an approved package for the restart to find.
fn load(
    app: &mut OpenCADStudio,
    path: &std::path::Path,
) -> (
    String,
    std::sync::Arc<ocs_plugin_api::process::PluginProcess>,
    InstalledPackage,
) {
    let loaded = {
        let mut host = HostSession::new(app, 0);
        crate::plugin::external::spawn_into_manager_for_tests(
            path,
            &mut host,
            crate::plugin::v4_support::notification_handler(),
        )
        .expect("spawn test plugin")
    };
    app.plugin_ui.loaded_plugin_ids.insert(loaded.0.clone());
    app.rebuild_ribbon_modules();
    let package = InstalledPackage::new(&loaded.0, path, loaded.1.manifest().api_version);
    (loaded.0, loaded.1, package)
}

fn runner(id: &str) -> Option<std::sync::Arc<ocs_plugin_api::process::PluginProcess>> {
    crate::plugin::external::with_manager(|manager| manager.process(id))
}

fn has_ribbon_tab(app: &OpenCADStudio, id: &str) -> bool {
    crate::plugin::ribbon_modules_enabled(&app.plugin_ui.disabled_plugins)
        .iter()
        .any(|module| module.id() == id)
}

#[test]
fn a_language_change_starts_the_loaded_plugins_again() {
    let Some(path) = test_plugin_path() else {
        return;
    };
    let _serial = crate::plugin::external::PROCESS_TESTS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut app = OpenCADStudio::new_for_test();
    let (id, before, _package) = load(&mut app, &path);

    let _ = app.update(Message::Options(OptionsMsg::LanguageChanged(crate::i18n::Language::EnUs)));
    let after = runner(&id);
    let alive = after.as_ref().is_some_and(|runner| runner.is_alive());
    let tab = has_ribbon_tab(&app, &id);
    let _ = app.update(Message::Options(OptionsMsg::LanguageChanged(crate::i18n::Language::System)));
    crate::plugin::external::remove_plugin_for_tests(&id);

    let after = after.expect("the plugin is loaded after the language change");
    assert!(
        !std::sync::Arc::ptr_eq(&before, &after),
        "the plugin kept the runner it started in the old language"
    );
    assert!(alive, "the plugin's new runner is not alive");
    assert!(
        tab,
        "the plugin's ribbon tab is gone after the language change"
    );
}

#[test]
fn a_language_change_waits_for_an_open_plugin_dialog() {
    let Some(path) = test_plugin_path() else {
        return;
    };
    let _serial = crate::plugin::external::PROCESS_TESTS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut app = OpenCADStudio::new_for_test();
    let (id, before, _package) = load(&mut app, &path);
    app.open_plugin_dialog(ocs_plugin_api::dialog::DialogDef::new("Dialog"));

    let _ = app.update(Message::Options(OptionsMsg::LanguageChanged(crate::i18n::Language::EnUs)));
    let during = runner(&id);
    app.plugins.plugin_dialog_state = None;
    app.active_modal = None;
    let _ = app.update(Message::Platform(PlatformMsg::DrainPluginRequests));
    let after = runner(&id);
    let _ = app.update(Message::Options(OptionsMsg::LanguageChanged(crate::i18n::Language::System)));
    crate::plugin::external::remove_plugin_for_tests(&id);

    let during = during.expect("the plugin is loaded while its dialog is open");
    assert!(
        std::sync::Arc::ptr_eq(&before, &during),
        "the plugin was started again under its open dialog"
    );
    let after = after.expect("the plugin is loaded after its dialog closed");
    assert!(
        !std::sync::Arc::ptr_eq(&before, &after),
        "the plugin was not started again once its dialog closed"
    );
}

/// The plugin's main ribbon tab carries the title its ribbon module gives,
/// as its extra tabs do, so a plugin can name it in the UI language. Runs
/// with the language probe plugin (`test.langprobe`), whose module title
/// ("Hello" in English) differs from its manifest name.
#[test]
fn a_plugin_tab_is_titled_by_its_ribbon_module() {
    let Some(path) = test_plugin_path() else {
        return;
    };
    let _serial = crate::plugin::external::PROCESS_TESTS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut app = OpenCADStudio::new_for_test();
    // Kept whole until the end: `load` may hand back more than the id.
    let loaded = load(&mut app, &path);
    let id = loaded.0.clone();
    app.rebuild_ribbon_modules();
    let owner = app.plugin_ui.tab_owners.get(id.as_str()).cloned();
    let title = crate::plugin::ribbon_modules_enabled(&app.plugin_ui.disabled_plugins)
        .iter()
        .find(|module| module.id() == id)
        .map(|module| module.title().to_string());
    crate::plugin::external::remove_plugin_for_tests(&id);
    if id != "test.langprobe" {
        return;
    }
    assert_eq!(
        title.as_deref(),
        Some("Hello"),
        "the tab carries the manifest name, not the ribbon module's title"
    );
    // By this the tab's function keys are found.
    assert_eq!(owner.as_deref(), Some("test.langprobe"), "the tab knows its plugin");
}
