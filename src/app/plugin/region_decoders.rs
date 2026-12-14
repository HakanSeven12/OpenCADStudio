//! Region decoders plugins offer (API v66): the rasters of the extensions a
//! loaded plugin declares under `region_decoders` are drawn through it, whole
//! and again for the part a view or a plot shows
//! (`ocs_model::media::region_decoder`).
//!
//! Each plugin that declares one gets a decoder in the registry, named
//! `plugin:<id>`. The decoder starts a second instance of the plugin, for
//! decoding alone, the first time a file of a declared extension is asked
//! for ([`PluginProcess::spawn_region_decoder`]): the registry is asked from
//! worker and plot threads, which cannot reach the plugin manager (it lives
//! on the app's thread), and a decode must not wait for a command of the
//! loaded instance.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ocs_model::media::region_decoder::{
    register_region_decoder, retain_region_decoders, RasterGeoref, RasterInfo, RegionDecoder,
};
use ocs_plugin_api::process::{PluginManager, PluginProcess, RegionDecoderSpec};

const PREFIX: &str = "plugin:";

/// Replace the plugin decoders in the registry with those of the plugins
/// `manager` holds now. Called when plugins load, reload, restart or are
/// removed; a decoding instance of a plugin that is gone stops with its
/// decoder.
pub(crate) fn sync(manager: &PluginManager) {
    clear();
    for (id, library, specs) in manager.region_decoder_sources() {
        register_region_decoder(Arc::new(PluginRegionDecoder::new(id, library, specs)));
    }
}

/// Remove every plugin decoder (the plugins shut down).
pub(crate) fn clear() {
    retain_region_decoders(|name| !name.starts_with(PREFIX));
}

/// The decoder of one plugin: its declared extensions, and the decoding
/// instance once started.
struct PluginRegionDecoder {
    name: String,
    plugin_id: String,
    library: PathBuf,
    specs: Vec<RegionDecoderSpec>,
    process: Mutex<Decoding>,
}

enum Decoding {
    NotStarted,
    Running(Arc<PluginProcess>),
    /// The instance could not start, or stopped: it is not started again
    /// until the plugins load again, so a broken plugin is not respawned on
    /// every image.
    Failed,
}

impl PluginRegionDecoder {
    fn new(plugin_id: String, library: PathBuf, specs: Vec<RegionDecoderSpec>) -> Self {
        Self {
            name: format!("{PREFIX}{plugin_id}"),
            plugin_id,
            library,
            specs,
            process: Mutex::new(Decoding::NotStarted),
        }
    }

    fn reads(&self, path: &str) -> bool {
        self.specs.iter().any(|spec| spec.reads(path))
    }

    /// The decoding instance, started on first use.
    fn process(&self) -> Option<Arc<PluginProcess>> {
        let mut state = self.process.lock().unwrap_or_else(|e| e.into_inner());
        match &*state {
            Decoding::Running(process) if process.is_alive() => return Some(Arc::clone(process)),
            Decoding::Running(_) => {
                eprintln!("[plugin] {}: the region decoding instance stopped", self.plugin_id);
                *state = Decoding::Failed;
                return None;
            }
            Decoding::Failed => return None,
            Decoding::NotStarted => {}
        }
        match PluginProcess::spawn_region_decoder(&self.library, &self.plugin_id) {
            Ok(process) => {
                let process = Arc::new(process);
                *state = Decoding::Running(Arc::clone(&process));
                Some(process)
            }
            Err(error) => {
                eprintln!(
                    "[plugin] {}: the region decoding instance did not start: {error}",
                    self.plugin_id
                );
                *state = Decoding::Failed;
                None
            }
        }
    }
}

impl RegionDecoder for PluginRegionDecoder {
    fn name(&self) -> &str {
        &self.name
    }

    fn info(&self, path: &str) -> Option<RasterInfo> {
        if !self.reads(path) {
            return None;
        }
        let info = match self.process()?.region_info(path) {
            Ok(info) => info?,
            Err(error) => {
                eprintln!("[plugin] {}: region info of {path}: {error}", self.plugin_id);
                return None;
            }
        };
        Some(RasterInfo {
            width: info.width,
            height: info.height,
            georef: info.georef.map(|g| RasterGeoref {
                transform: g.transform,
                metres: g.metres,
            }),
        })
    }

    fn decode_region(
        &self,
        path: &str,
        rect: [u32; 4],
        out: (u32, u32),
    ) -> Result<Vec<u8>, String> {
        let process = self
            .process()
            .ok_or_else(|| format!("{}: no region decoding instance", self.plugin_id))?;
        process
            .decode_region(path, rect, out)
            .map_err(|error| error.to_string())
    }
}

impl Drop for PluginRegionDecoder {
    fn drop(&mut self) {
        let state = std::mem::replace(
            self.process.get_mut().unwrap_or_else(|e| e.into_inner()),
            Decoding::NotStarted,
        );
        if let Decoding::Running(process) = state {
            process.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_decoder_answers_only_for_its_extensions() {
        let decoder = PluginRegionDecoder::new(
            "acme".into(),
            PathBuf::from("missing-plugin.dll"),
            vec![RegionDecoderSpec {
                name: "ecw".into(),
                extensions: vec!["ecw".into()],
            }],
        );
        assert_eq!(decoder.name(), "plugin:acme");
        // Another extension never starts the decoding instance.
        assert!(decoder.info("C:/ortho/a.tif").is_none());
        assert!(matches!(
            *decoder.process.lock().unwrap_or_else(|e| e.into_inner()),
            Decoding::NotStarted
        ));
        // A library that cannot start fails once and is not started again.
        assert!(decoder.info("C:/ortho/a.ecw").is_none());
        assert!(matches!(
            *decoder.process.lock().unwrap_or_else(|e| e.into_inner()),
            Decoding::Failed
        ));
        assert!(decoder.decode_region("C:/ortho/a.ecw", [0, 0, 1, 1], (1, 1)).is_err());
    }
}
