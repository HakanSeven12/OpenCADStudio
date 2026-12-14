//! Region decoders a plugin offers (API v66): rasters the host draws through
//! the plugin, whole and again for the part a view or a plot shows.
//!
//! A plugin lists the extensions it reads under the `region_decoders` key of
//! its declarations. The host asks a second instance of the plugin, started
//! for decoding alone ([`PluginProcess::spawn_region_decoder`]): the views
//! and the plot ask from their worker threads, and a decode must neither wait
//! for a command of the plugin (its connection refuses calls while one runs)
//! nor hold the connection the user's commands go through. The pixels come
//! back in a file the host creates and the runner maps.

use super::*;
use crate::host::RegionRasterInfo;

/// One `region_decoders` entry of a plugin's declarations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionDecoderSpec {
    /// The decoder's name, unique within the plugin.
    pub name: String,
    /// File extensions it reads, lower case, without the dot.
    pub extensions: Vec<String>,
}

impl RegionDecoderSpec {
    /// Whether this decoder reads `path`, by its extension.
    pub fn reads(&self, path: &str) -> bool {
        let Some(extension) = Path::new(path.trim()).extension().and_then(|e| e.to_str()) else {
            return false;
        };
        self.extensions
            .iter()
            .any(|own| own.eq_ignore_ascii_case(extension))
    }
}

impl PluginProcess {
    /// The region decoders the plugin declares (API v66). Empty for a plugin
    /// that predates them; an entry without a text `name` or without any
    /// text extension is skipped.
    pub fn region_decoder_specs(&self) -> Vec<RegionDecoderSpec> {
        if self.manifest.api_version < 66 {
            return Vec::new();
        }
        specs(self.declarations_json.as_ref())
    }

    /// Start the instance of the plugin at `cdylib_path` that serves region
    /// decodes. It serves no document: its requests reach a host with none,
    /// and its notifications are dropped, so the panels, grips and classes
    /// it declares on start do not reach the drawing (the loaded instance
    /// already declared them).
    pub fn spawn_region_decoder(
        cdylib_path: &Path,
        expected_id: &str,
    ) -> Result<Self, PluginError> {
        let mut host = NullHost::default();
        let handler: NotificationHandler = Arc::new(|_id, _command, _notification| {});
        Self::spawn(
            cdylib_path,
            &mut host,
            handler,
            Some(expected_id),
            &|_kind| false,
            &|_kind, _path| crate::recipe::RecipeFieldFact::UNLISTED,
        )
    }

    /// Size and georeference of the raster at `path`, from the plugin's
    /// region decoder (API v66). `Ok(None)` when the plugin does not read
    /// it, or predates region decoders.
    pub fn region_info(&self, path: &str) -> Result<Option<RegionRasterInfo>, PluginError> {
        let Some(v4) = self.v4.as_ref().filter(|_| self.manifest.api_version >= 66) else {
            return Ok(None);
        };
        let req = HostRequest::RegionInfo {
            path: path.to_owned(),
        };
        match self.call_unhosted(v4, req, &mut |_| {})? {
            HostResponse::RegionInfo(info) => Ok(info),
            HostResponse::Error(error) => Err(PluginError::Runner(error)),
            other => Err(PluginError::UnexpectedResponse(Box::new(other))),
        }
    }

    /// The source pixels `rect` (`[x, y, w, h]`) of `path` resampled to
    /// `out`, as `out.0 × out.1` RGBA rows, top row first, from the plugin's
    /// region decoder (API v66). The runner writes them into a file created
    /// here for this request and removed after it.
    pub fn decode_region(
        &self,
        path: &str,
        rect: [u32; 4],
        out: (u32, u32),
    ) -> Result<Vec<u8>, PluginError> {
        let Some(v4) = self.v4.as_ref().filter(|_| self.manifest.api_version >= 66) else {
            return Err(PluginError::Runner(
                "the plugin predates region decoders (API v66)".into(),
            ));
        };
        let length = u64::from(out.0)
            .checked_mul(u64::from(out.1))
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| PluginError::Runner(format!("region of {out:?} pixels is too large")))?;
        let pixels = RegionPixelFile::create(length)?;
        let req = HostRequest::DecodeRegion {
            path: path.to_owned(),
            rect,
            out,
            pixels: pixels.path.to_string_lossy().into_owned(),
        };
        match self.call_unhosted(v4, req, &mut |_| {})? {
            HostResponse::Bool(true) => pixels.read(),
            HostResponse::Error(error) => Err(PluginError::Runner(error)),
            other => Err(PluginError::UnexpectedResponse(Box::new(other))),
        }
    }
}

/// The file one decode's pixels travel through: created at its full length
/// by the host, written by the runner through a mapping, read back here and
/// removed when dropped.
struct RegionPixelFile {
    path: PathBuf,
    length: u64,
}

impl RegionPixelFile {
    fn create(length: u64) -> Result<Self, PluginError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "ocs_plugin_region_{}_{}_{}.rgba",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0),
        ));
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        let pixels = Self { path, length };
        file.set_len(length)?;
        Ok(pixels)
    }

    fn read(&self) -> Result<Vec<u8>, PluginError> {
        let bytes = std::fs::read(&self.path)?;
        if bytes.len() as u64 != self.length {
            return Err(PluginError::Runner(format!(
                "region pixels {}: {} bytes, {} expected",
                self.path.display(),
                bytes.len(),
                self.length
            )));
        }
        Ok(bytes)
    }
}

impl Drop for RegionPixelFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The `region_decoders` entries of a plugin's declarations.
fn specs(declarations: Option<&serde_json::Value>) -> Vec<RegionDecoderSpec> {
    declarations
        .and_then(|json| json.get("region_decoders"))
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|entry| {
                    let name = entry.get("name")?.as_str()?.trim();
                    let extensions: Vec<String> = entry
                        .get("extensions")?
                        .as_array()?
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
                        .filter(|e| !e.is_empty())
                        .collect();
                    (!name.is_empty() && !extensions.is_empty()).then(|| RegionDecoderSpec {
                        name: name.to_owned(),
                        extensions,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{specs, RegionDecoderSpec, RegionPixelFile};

    #[test]
    fn region_decoder_entries_are_read_from_the_declarations() {
        let json = serde_json::json!({
            "region_decoders": [
                {"name": "ecw", "extensions": [".ECW", "jp2", ""]},
                {"name": "", "extensions": ["x"]},
                {"name": "none", "extensions": []},
                {"extensions": ["y"]}
            ]
        });
        assert_eq!(
            specs(Some(&json)),
            vec![RegionDecoderSpec {
                name: "ecw".into(),
                extensions: vec!["ecw".into(), "jp2".into()],
            }]
        );
        assert!(specs(None).is_empty());
        let spec = &specs(Some(&json))[0];
        assert!(spec.reads("C:/ortho/Tile 1.EcW"));
        assert!(!spec.reads("C:/ortho/tile.tif"));
        assert!(!spec.reads("C:/ortho/ecw"));
    }

    /// A fake runner answering one RegionInfo and one DecodeRegion as the
    /// real runner does: the pixels go into the host's file.
    fn decoding_runner(
        mut peer: interprocess::local_socket::Stream,
    ) -> std::thread::JoinHandle<()> {
        use crate::host::{RegionRasterGeoref, RegionRasterInfo};
        use crate::ipc::protocol::{HostRequest, HostResponse};
        use crate::ipc::transport::{recv, send};
        use crate::ipc::v4::protocol::{HostToPluginV4, PluginToHostV4};
        std::thread::spawn(move || {
            match recv::<HostToPluginV4>(&mut peer).expect("read the info request") {
                HostToPluginV4::Request {
                    id,
                    payload: HostRequest::RegionInfo { path },
                } => {
                    assert_eq!(path, "C:/ortho/m.ecw");
                    let info = RegionRasterInfo {
                        width: 640,
                        height: 480,
                        georef: Some(RegionRasterGeoref {
                            transform: [100.0, 0.5, 0.0, 200.0, 0.0, -0.5],
                            metres: true,
                        }),
                    };
                    let answer = PluginToHostV4::Response {
                        id,
                        payload: HostResponse::RegionInfo(Some(info)),
                    };
                    send(&mut peer, &answer).expect("answer the info");
                }
                other => panic!("unexpected: {other:?}"),
            }
            match recv::<HostToPluginV4>(&mut peer).expect("read the decode request") {
                HostToPluginV4::Request {
                    id,
                    payload:
                        HostRequest::DecodeRegion {
                            path,
                            rect,
                            out,
                            pixels,
                        },
                } => {
                    assert_eq!((path.as_str(), rect, out), ("C:/ortho/m.ecw", [10, 20, 64, 32], (4, 2)));
                    let rgba: Vec<u8> = (0..32).collect();
                    crate::runner::write_region_pixels(&pixels, out, &rgba).expect("write");
                    let answer = PluginToHostV4::Response {
                        id,
                        payload: HostResponse::Bool(true),
                    };
                    send(&mut peer, &answer).expect("answer the decode");
                }
                other => panic!("unexpected: {other:?}"),
            }
        })
    }

    /// The view and the plot ask from their own threads: the info and the
    /// pixels a plugin returns reach the caller, the pixels through the file.
    #[test]
    fn a_worker_thread_reads_a_region_through_the_plugin() {
        use crate::host::PluginNotification;
        use crate::process::timeout_tests::{connected_pair, fake_process, kill_fake_runner};
        use crate::process::v4::V4Connection;
        use crate::test_lock::ENV_LOCK;
        use std::sync::Arc;
        let _env_guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (host_stream, peer) = connected_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let (mut process, _unused_runner_stream) = fake_process();
        process.v4 = Some(V4Connection::new(host_stream, handler, None).expect("v4 connection"));
        process.manifest.api_version = 66;
        let process = Arc::new(process);
        let runner = decoding_runner(peer);
        let worker = {
            let process = Arc::clone(&process);
            std::thread::spawn(move || {
                let info = process.region_info("C:/ortho/m.ecw").expect("info answered");
                let pixels = process
                    .decode_region("C:/ortho/m.ecw", [10, 20, 64, 32], (4, 2))
                    .expect("decode answered");
                (info, pixels)
            })
        };
        let (info, pixels) = worker.join().expect("worker thread");
        runner.join().expect("runner thread");
        let info = info.expect("the plugin reads the file");
        assert_eq!((info.width, info.height), (640, 480));
        assert_eq!(info.georef.map(|g| g.transform[1]), Some(0.5));
        assert_eq!(pixels, (0..32).collect::<Vec<u8>>());
        kill_fake_runner(&process);
    }

    /// A plugin built before v66 reads nothing, without a call.
    #[test]
    fn a_plugin_before_v66_reads_no_raster() {
        use crate::process::timeout_tests::fake_process;
        let (mut process, _unused_runner_stream) = fake_process();
        process.manifest.api_version = 65;
        assert!(process.region_decoder_specs().is_empty());
        assert!(matches!(process.region_info("a.ecw"), Ok(None)));
        assert!(process.decode_region("a.ecw", [0, 0, 1, 1], (1, 1)).is_err());
    }

    #[test]
    fn the_pixel_file_has_its_length_and_goes_away() {
        let file = RegionPixelFile::create(12).expect("create");
        let path = file.path.clone();
        assert_eq!(std::fs::metadata(&path).expect("exists").len(), 12);
        assert_eq!(file.read().expect("read"), vec![0; 12]);
        drop(file);
        assert!(!path.exists());
    }
}
