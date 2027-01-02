//! The add-on catalog as the host reads it: the registry entries, the
//! release a registry entry offers, and the packages found on disk. The
//! plugin host (`plugin::external`) fills these; the Plugin Manager shows
//! them.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// An add-on package found on disk (not necessarily loaded or compatible).
#[derive(Debug, Clone)]
pub struct ExternalPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// GitHub source in `owner/repo` form. New marketplace installs persist
    /// this beside the manifest so their README remains discoverable even when
    /// an older `plugin.toml` does not declare `repository`.
    pub repository: Option<String>,
    pub api_version: u32,
    /// Full codec (`acadrust`) git source used by the plugin.
    pub acadrust_source: Option<String>,
    /// Whether `[opencad]` declares `acadrust_source`.
    pub acadrust_declared: bool,
    /// Full `rustc --version` output used by the plugin.
    pub rustc_version: Option<String>,
    /// Whether `[opencad]` declares `rustc_version`.
    pub rustc_declared: bool,
    /// The wire schema the package was built for (`[opencad] wire_schema`),
    /// checked before its runner starts; none when it does not say (#3898).
    pub wire_schema: Option<String>,
    pub ribbon_order: i32,
    pub command_prefixes: Vec<String>,
    /// The format new drawings are first saved in while the user has not
    /// picked one (`[opencad] default_save_format`).
    pub default_save_format: Option<String>,
    /// The keys of the plugin while one of its ribbon tabs is shown
    /// (`[shortcuts]`), each with the command it runs.
    pub shortcuts: BTreeMap<String, String>,
    /// The package directory under the plugins folder.
    pub dir: PathBuf,
    /// True when the package ships inside the application rather than the
    /// per-user plugin directory.
    pub bundled: bool,
    /// Whether a native library for this platform sits beside `plugin.toml`.
    pub lib_present: bool,
    /// Explicit library filename declared as `library` in `plugin.toml`. When
    /// set, only that exact file is accepted as the package's native library
    /// instead of the first file with the platform extension (an additive,
    /// optional key — older packages are unaffected).
    pub library: Option<String>,
}

/// One entry in the curated plugin registry (`plugins/registry.json`).
#[derive(Debug, Clone)]
pub struct RegistryEntry {
    pub repo: String,
    pub name: String,
    pub description: String,
    /// Optional hex SHA-256 digests keyed by release asset filename.
    pub sha256: BTreeMap<String, String>,
}

/// Pending user consent for a newly dropped-in third-party native plugin
/// package, or re-consent when an approved package's binary changed on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPluginApproval {
    pub id: String,
    pub name: String,
    pub version: String,
    pub repository: Option<String>,
    pub library: String,
    pub sha256: String,
    pub previous_sha256: Option<String>,
}

/// Installable release metadata shown by the marketplace before download.
#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag: String,
    pub api_version: u32,
    /// Full codec (`acadrust`) git source used by the release.
    pub acadrust_source: Option<String>,
    /// Whether `[opencad]` declares `acadrust_source`.
    pub acadrust_declared: bool,
    /// Whether the release matches this host.
    pub acadrust_compatible: bool,
    /// Full `rustc --version` output used by the release.
    pub rustc_version: Option<String>,
    /// Whether `[opencad]` declares `rustc_version`.
    pub rustc_declared: bool,
    /// Whether the release's rustc matches this host.
    pub rustc_compatible: bool,
    /// The wire schema the release names in its `plugin.toml`.
    pub wire_schema: Option<String>,
    /// Whether the release reads the codec types as this host writes them.
    pub wire_schema_compatible: bool,
}

impl ExternalPlugin {
    /// True when the package's API version is supported by this host.
    pub fn api_compatible(&self) -> bool {
        ocs_plugin_api::manifest::host_accepts_plugin_version(self.api_version)
    }

    /// Returns whether the package's dependency fingerprint matches the host.
    pub fn acadrust_compatible(&self) -> bool {
        acadrust_source_compatible(
            self.api_version,
            self.acadrust_declared,
            self.acadrust_source.as_deref(),
        )
    }

    /// Returns whether the package's rustc matches the host.
    pub fn rustc_compatible(&self) -> bool {
        if !ocs_plugin_api::version_info::uses_acadrust_gate(self.api_version) {
            return true;
        }
        match self.rustc_version.as_deref() {
            None | Some("") => false,
            Some(version) => ocs_plugin_api::version_info::rustc_versions_compatible(
                version,
                ocs_plugin_api::version_info::host_rustc_version(),
            ),
        }
    }

    /// Returns whether the package reads the codec types as this host writes
    /// them. A package that does not name its schema is checked by its runner.
    pub fn wire_schema_compatible(&self) -> bool {
        wire_schema_compatible(self.api_version, self.wire_schema.as_deref())
    }

    /// Returns whether the package can be loaded.
    #[allow(dead_code)] // plugin-host surface (issue #100); not yet wired
    pub fn loadable(&self) -> bool {
        self.api_compatible()
            && self.acadrust_compatible()
            && self.rustc_compatible()
            && self.wire_schema_compatible()
            && self.lib_present
    }
}

/// Whether a package's acadrust source matches the host's, for the API
/// versions that check it.
pub fn acadrust_source_compatible(
    api_version: u32,
    declared: bool,
    source: Option<&str>,
) -> bool {
    !ocs_plugin_api::version_info::uses_acadrust_gate(api_version)
        || declared
            && source.is_some_and(|source| {
                !source.is_empty()
                    && ocs_plugin_api::version_info::acadrust_sources_compatible(
                        source,
                        ocs_plugin_api::version_info::host_acadrust_source(),
                    )
            })
}

/// Whether a package of `api_version` built for wire schema `schema` reads the
/// codec types as this host writes them. Only self-hosted packages (API v14+)
/// are matched on the schema; one that does not name it passes here.
pub fn wire_schema_compatible(api_version: u32, schema: Option<&str>) -> bool {
    wire_schema_compatible_with(api_version, schema, ocs_plugin_api::version_info::wire_schema())
}

/// [`wire_schema_compatible`] with a host that writes `host` (another
/// release's, for the update notice). A package that does not name its schema
/// was built for this host's: it stays compatible only while `host` is ours.
pub fn wire_schema_compatible_with(api_version: u32, schema: Option<&str>, host: &str) -> bool {
    if api_version < ocs_plugin_api::version_info::SELF_HOSTED_API_VERSION {
        return true;
    }
    match schema.filter(|schema| !schema.is_empty()) {
        Some(schema) => {
            schema.eq_ignore_ascii_case(host)
                || schema.eq_ignore_ascii_case(ocs_plugin_api::version_info::WIRE_SCHEMA_NONE)
        }
        None => host.eq_ignore_ascii_case(ocs_plugin_api::version_info::wire_schema()),
    }
}

/// The load error for a package built for another wire schema, worded as its
/// runner words the refusal so the card names it the same way.
pub fn wire_schema_mismatch_error(schema: &str) -> String {
    format!(
        "plugin reads codec types of wire schema {schema}, but the host writes {}; \
         rebuild the plugin against this host's ocs_plugin_api",
        ocs_plugin_api::version_info::wire_schema()
    )
}
