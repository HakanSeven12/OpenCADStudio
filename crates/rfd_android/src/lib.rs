//! Stands in for `rfd` on Android, which it has no backend for: the crates
//! that pick files name it `rfd` there, and every dialog comes back cancelled.
// ponytail: no picker yet; open and save through the Storage Access
// Framework (an Intent over JNI) to give Android real file dialogs.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct FileDialog;

impl FileDialog {
    pub fn new() -> Self {
        Self
    }
    pub fn add_filter(self, _name: impl Into<String>, _extensions: &[impl ToString]) -> Self {
        self
    }
    pub fn set_directory<P: AsRef<Path>>(self, _path: P) -> Self {
        self
    }
    pub fn set_file_name(self, _name: impl Into<String>) -> Self {
        self
    }
    pub fn set_title(self, _title: impl Into<String>) -> Self {
        self
    }
    pub fn set_parent<W: ?Sized>(self, _parent: &W) -> Self {
        self
    }
    pub fn set_can_create_directories(self, _can: bool) -> Self {
        self
    }
    pub fn pick_file(self) -> Option<PathBuf> {
        None
    }
    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        None
    }
    pub fn pick_folder(self) -> Option<PathBuf> {
        None
    }
    pub fn pick_folders(self) -> Option<Vec<PathBuf>> {
        None
    }
    pub fn save_file(self) -> Option<PathBuf> {
        None
    }
}

#[derive(Debug, Clone, Default)]
pub struct AsyncFileDialog(FileDialog);

impl AsyncFileDialog {
    pub fn new() -> Self {
        Self(FileDialog)
    }
    pub fn add_filter(self, _name: impl Into<String>, _extensions: &[impl ToString]) -> Self {
        self
    }
    pub fn set_directory<P: AsRef<Path>>(self, _path: P) -> Self {
        self
    }
    pub fn set_file_name(self, _name: impl Into<String>) -> Self {
        self
    }
    pub fn set_title(self, _title: impl Into<String>) -> Self {
        self
    }
    pub fn set_parent<W: ?Sized>(self, _parent: &W) -> Self {
        self
    }
    pub fn set_can_create_directories(self, _can: bool) -> Self {
        self
    }
    pub async fn pick_file(self) -> Option<FileHandle> {
        None
    }
    pub async fn pick_files(self) -> Option<Vec<FileHandle>> {
        None
    }
    pub async fn pick_folder(self) -> Option<FileHandle> {
        None
    }
    pub async fn pick_folders(self) -> Option<Vec<FileHandle>> {
        None
    }
    pub async fn save_file(self) -> Option<FileHandle> {
        None
    }
}

#[derive(Debug, Clone)]
pub struct FileHandle(PathBuf);

impl FileHandle {
    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn file_name(&self) -> String {
        self.0.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
    }
    pub async fn read(&self) -> Vec<u8> {
        std::fs::read(&self.0).unwrap_or_default()
    }
    pub async fn write(&self, data: &[u8]) -> std::io::Result<()> {
        std::fs::write(&self.0, data)
    }
}

impl From<PathBuf> for FileHandle {
    fn from(path: PathBuf) -> Self {
        Self(path)
    }
}
