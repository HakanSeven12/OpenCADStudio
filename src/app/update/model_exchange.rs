//! How the application handles `ModelExchangeMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ModelExchangeMsg;

impl OpenCADStudio {
    pub(super) fn update_model_exchange(&mut self, msg: ModelExchangeMsg) -> Task<Message> {
        match msg {
            ModelExchangeMsg::StlExport => {
                let i = self.active_tab;
                if self.tabs[i].scene.models.meshes.is_empty() {
                    self.command_line
                        .push_error(crate::t!("STLOUT: no 3D mesh data in this drawing.").as_ref());
                    return Task::none();
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(
                        async {
                            crate::sys::file_dialog()
                                .set_title(crate::t!("Export STL").as_ref())
                                .set_file_name("export.stl")
                                .add_filter(crate::t!("STL Files").as_ref(), &["stl"])
                                .add_filter(crate::t!("All Files").as_ref(), &["*"])
                                .save_file()
                                .await
                                .map(|h| crate::sys::handle_path(&h))
                        },
                        |v0| Message::ModelExchange(ModelExchangeMsg::StlExportPath(v0)),
                    )
                }
                // Web: rfd's save dialog shows no UI, so skip straight to a
                // virtual path — the browser download supplies the file name.
                #[cfg(target_arch = "wasm32")]
                {
                    let stem = self.tabs[i]
                        .current_path
                        .as_deref()
                        .and_then(|p: &std::path::Path| p.file_stem())
                        .map(|s: &std::ffi::OsStr| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "drawing".into());
                    Task::perform(
                        crate::io::stl::pick_stl_path_owned(stem),
                        |v0| Message::ModelExchange(ModelExchangeMsg::StlExportPath(v0)),
                    )
                }
            }
            ModelExchangeMsg::StlExportPath(Some(path)) => self.on_stl_export_path_some(path),
            ModelExchangeMsg::StlExportPath(None) => Task::none(),
            ModelExchangeMsg::StlExportFinished(path, result) => {
                match result {
                    Ok(()) => self.command_line.push_output(
                        crate::tf!("STLOUT: exported to \"{}\"", path.display()).as_ref(),
                    ),
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("STLOUT: {error}").as_ref()),
                }
                Task::none()
            }
            // ── STEP AP214 export ─────────────────────────────────────────
            ModelExchangeMsg::StepExport => {
                let i = self.active_tab;
                if self.tabs[i].scene.models.meshes.is_empty() {
                    self.command_line.push_error(
                        crate::t!("STEPOUT: no 3D mesh data in this drawing.").as_ref(),
                    );
                    return Task::none();
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(
                        async {
                            crate::sys::file_dialog()
                                .set_title(crate::t!("Export STEP AP214").as_ref())
                                .set_file_name("export.step")
                                .add_filter(crate::t!("STEP Files").as_ref(), &["step", "stp"])
                                .add_filter(crate::t!("All Files").as_ref(), &["*"])
                                .save_file()
                                .await
                                .map(|h| crate::sys::handle_path(&h))
                        },
                        |v0| Message::ModelExchange(ModelExchangeMsg::StepExportPath(v0)),
                    )
                }
                // Web: rfd's save dialog shows no UI, so skip straight to a
                // virtual path — the browser download supplies the file name.
                #[cfg(target_arch = "wasm32")]
                {
                    let stem = self.tabs[i]
                        .current_path
                        .as_deref()
                        .and_then(|p: &std::path::Path| p.file_stem())
                        .map(|s: &std::ffi::OsStr| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "drawing".into());
                    Task::perform(
                        crate::io::step::pick_step_path_owned(stem),
                        |v0| Message::ModelExchange(ModelExchangeMsg::StepExportPath(v0)),
                    )
                }
            }
            // ── FBX export ────────────────────────────────────────────────
            ModelExchangeMsg::FbxExport => {
                let i = self.active_tab;
                if self.tabs[i].scene.models.meshes.is_empty() {
                    self.command_line.push_error(
                        crate::t!("FBXEXPORT: no 3D mesh data in this drawing.").as_ref(),
                    );
                    return Task::none();
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(
                        async {
                            crate::sys::file_dialog()
                                .set_title(crate::t!("Export FBX").as_ref())
                                .set_file_name("export.fbx")
                                .add_filter(crate::t!("FBX Files").as_ref(), &["fbx"])
                                .add_filter(crate::t!("All Files").as_ref(), &["*"])
                                .save_file()
                                .await
                                .map(|h| crate::sys::handle_path(&h))
                        },
                        |v0| Message::ModelExchange(ModelExchangeMsg::FbxExportPath(v0)),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let stem = self.tabs[i]
                        .current_path
                        .as_deref()
                        .and_then(|p: &std::path::Path| p.file_stem())
                        .map(|s: &std::ffi::OsStr| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "drawing".into());
                    Task::perform(
                        crate::io::fbx::pick_fbx_path_owned(stem),
                        |v0| Message::ModelExchange(ModelExchangeMsg::FbxExportPath(v0)),
                    )
                }
            }
            ModelExchangeMsg::FbxExportPath(Some(path)) => self.on_fbx_export_path_some(path),
            ModelExchangeMsg::FbxExportPath(None) => Task::none(),
            ModelExchangeMsg::FbxExportFinished(path, result) => {
                match result {
                    Ok(()) => self.command_line.push_output(
                        crate::tf!("FBXEXPORT: exported to \"{}\"", path.display()).as_ref(),
                    ),
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("FBXEXPORT: {error}").as_ref()),
                }
                Task::none()
            }
            ModelExchangeMsg::StepExportPath(Some(path)) => self.on_step_export_path_some(path),
            ModelExchangeMsg::StepExportPath(None) => Task::none(),
            ModelExchangeMsg::StepExportFinished(path, result) => {
                match result {
                    Ok(()) => self.command_line.push_output(
                        crate::tf!("STEPOUT: exported to \"{}\"", path.display()).as_ref(),
                    ),
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("STEPOUT: {error}").as_ref()),
                }
                Task::none()
            }
            // ── OBJ import ────────────────────────────────────────────────
            #[cfg(not(target_arch = "wasm32"))]
            ModelExchangeMsg::ObjImport => Task::perform(
                async {
                    crate::sys::file_dialog()
                        .set_title(crate::t!("Import OBJ Mesh").as_ref())
                        .add_filter(crate::t!("Wavefront OBJ").as_ref(), &["obj", "OBJ"])
                        .add_filter("glTF", &["gltf", "glb", "GLTF", "GLB"])
                        .add_filter(crate::t!("All Files").as_ref(), &["*"])
                        .pick_file()
                        .await
                        .map(|h| crate::sys::handle_path(&h))
                },
                |v0| Message::ModelExchange(ModelExchangeMsg::ObjImportPath(v0)),
            ),
            // Web: the browser picker hands back a handle whose bytes must be
            // read directly — the name-only `PathBuf` it maps to cannot be
            // opened — so pick, read, and parse in one step and feed the
            // shared finished handler. A cancelled picker stays silent.
            #[cfg(target_arch = "wasm32")]
            ModelExchangeMsg::ObjImport => {
                let tab_id = self.tabs[self.active_tab].id;
                Task::perform(
                    async move {
                        let handle = crate::sys::file_dialog()
                            .set_title(crate::t!("Import OBJ Mesh").as_ref())
                            .add_filter(crate::t!("Wavefront OBJ").as_ref(), &["obj", "OBJ"])
                        .add_filter("glTF", &["gltf", "glb", "GLTF", "GLB"])
                            .add_filter(crate::t!("All Files").as_ref(), &["*"])
                            .pick_file()
                            .await?;
                        let path = crate::sys::handle_path(&handle);
                        let bytes = handle.read().await;
                        let result = crate::io::obj::parse_mesh_file(&path, &bytes, None, None)
                            .ok_or_else(|| "no usable geometry in file".to_string());
                        Some((tab_id, path, result))
                    },
                    |picked| match picked {
                        Some((tab_id, path, result)) => {
                            Message::ModelExchange(ModelExchangeMsg::ObjImportFinished(tab_id, path, result))
                        }
                        None => Message::Noop,
                    },
                )
            }
            ModelExchangeMsg::ObjImportPath(Some(path)) => self.on_obj_import_path_some(path),
            ModelExchangeMsg::ObjImportPath(None) => Task::none(),
            ModelExchangeMsg::ObjImportFinished(tab_id, path, result) => {
                match result {
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("IMPORTOBJ: {error}").as_ref()),
                    Ok(meshes) => {
                        let Some(i) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
                            self.command_line.push_info(
                                crate::t!("IMPORTOBJ: target drawing was closed.").as_ref(),
                            );
                            return Task::none();
                        };
                        let file_stem = path
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "obj_mesh".into());
                        self.push_undo_snapshot(i, "IMPORTOBJ");
                        let count = meshes
                            .into_iter()
                            .map(|mesh| {
                                self.tabs[i].scene.add_entity(document::EntityType::Mesh(mesh))
                            })
                            .filter(|handle| !handle.is_null())
                            .count();
                        if count > 0 {
                            self.tabs[i].dirty = true;
                            self.command_line.push_output(
                                crate::tf!("IMPORTOBJ: imported \"{file_stem}\" as mesh.").as_ref(),
                            );
                        }
                    }
                }
                Task::none()
            }
        }
    }
}
