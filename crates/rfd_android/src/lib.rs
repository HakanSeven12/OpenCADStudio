//! Stands in for `rfd` on Android, which it has no backend for: the crates
//! that pick files name it `rfd` there. Opening a file goes through the
//! system picker (`OcsActivity.pickFile`), which hands back a copy in the
//! app's cache; saving goes through the system's "save as" picker
//! (`OcsActivity.createFile`), which hands back a path in the cache. The
//! activity writes each copy back to its document once the app writes it
//! (#5031).
// ponytail: folders and multi-pick cancel.

use std::path::{Path, PathBuf};

/// Open `url` in the app the system has for it (a browser for a web page).
pub fn view_url(url: &str) {
    #[cfg(target_os = "android")]
    java::with_activity(|env, activity| {
        let url = env.new_string(url)?;
        env.call_method(
            activity,
            jni::jni_str!("view"),
            jni::jni_sig!((JString) -> void),
            &[jni::objects::JValue::Object(&url)],
        )?;
        Ok(())
    });
    #[cfg(not(target_os = "android"))]
    let _ = url;
}

/// Next drawing handed to `OcsActivity` via `ACTION_VIEW` / `ACTION_SEND`,
/// already copied into the app's cache directory.
pub fn take_pending_open() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    {
        let path = java::with_activity(|env, activity| {
            let class = env.get_object_class(activity)?;
            let value = env
                .call_static_method(
                    &class,
                    jni::jni_str!("takePendingOpen"),
                    jni::jni_sig!(() -> JString),
                    &[],
                )?
                .l()?;
            if value.is_null() {
                return Ok(None);
            }
            let value = env.cast_local::<jni::objects::JString>(value)?;
            Ok(Some(value.try_to_string(env)?))
        })??;
        return (!path.is_empty()).then(|| PathBuf::from(path));
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

/// The file the user picked, copied where the app can read it by path; with
/// `create`, the file the user named (`create` filled in) to save, as a path
/// the app writes.
fn pick(create: Option<String>) -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    {
        java::with_activity(|env, activity| {
            match &create {
                Some(name) => {
                    let name = env.new_string(name)?;
                    env.call_method(
                        activity,
                        jni::jni_str!("createFile"),
                        jni::jni_sig!((JString) -> void),
                        &[jni::objects::JValue::Object(&name)],
                    )?;
                }
                None => {
                    env.call_method(activity, jni::jni_str!("pickFile"), jni::jni_sig!(() -> void), &[])?;
                }
            }
            Ok(())
        })?;
        // The picker answers on the Java main thread; this one waits for it
        // (the app is behind the picker until then).
        loop {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let picked = java::with_activity(|env, activity| {
                let class = env.get_object_class(activity)?;
                let value = env
                    .call_static_method(&class, jni::jni_str!("takePicked"), jni::jni_sig!(() -> JString), &[])?
                    .l()?;
                if value.is_null() {
                    return Ok(None);
                }
                let value = env.cast_local::<jni::objects::JString>(value)?;
                Ok(Some(value.try_to_string(env)?))
            })?;
            match picked {
                None => continue,
                Some(path) if path.is_empty() => return None,
                Some(path) => return Some(PathBuf::from(path)),
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = create;
        None
    }
}

#[cfg(target_os = "android")]
pub use java::set_activity;

#[cfg(target_os = "android")]
mod java {
    use jni::objects::JObject;
    use std::sync::OnceLock;

    /// The Java VM and the activity (a global reference the app keeps).
    static ACTIVITY: OnceLock<(usize, usize)> = OnceLock::new();

    /// Given once at start-up by the app's entry point.
    pub fn set_activity(vm: *mut std::ffi::c_void, activity: *mut std::ffi::c_void) {
        let _ = ACTIVITY.set((vm as usize, activity as usize));
    }

    /// Run `f` with the app's activity (`OcsActivity`); `None` and a log
    /// line when the call fails.
    pub fn with_activity<T>(
        f: impl FnOnce(&mut jni::Env, &JObject) -> jni::errors::Result<T>,
    ) -> Option<T> {
        let &(vm, activity) = ACTIVITY.get()?;
        let vm = unsafe { jni::JavaVM::from_raw(vm as *mut _) };
        vm.attach_current_thread(|env| {
            let activity = unsafe { JObject::from_raw(env, activity as jni::sys::jobject) };
            f(env, &activity)
        })
        .map_err(|err| log::warn!("OcsActivity call failed: {err:?}"))
        .ok()
    }
}

#[derive(Debug, Clone, Default)]
pub struct FileDialog {
    /// The name a save starts with.
    name: Option<String>,
}

impl FileDialog {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add_filter(self, _name: impl Into<String>, _extensions: &[impl ToString]) -> Self {
        self
    }
    pub fn set_directory<P: AsRef<Path>>(self, _path: P) -> Self {
        self
    }
    pub fn set_file_name(self, name: impl Into<String>) -> Self {
        Self { name: Some(name.into()) }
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
        pick(None)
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
        pick(Some(self.name.unwrap_or_else(|| "Drawing1.dwg".into())))
    }
}

#[derive(Debug, Clone, Default)]
pub struct AsyncFileDialog(FileDialog);

impl AsyncFileDialog {
    pub fn new() -> Self {
        Self(FileDialog::new())
    }
    pub fn add_filter(self, _name: impl Into<String>, _extensions: &[impl ToString]) -> Self {
        self
    }
    pub fn set_directory<P: AsRef<Path>>(self, _path: P) -> Self {
        self
    }
    pub fn set_file_name(self, name: impl Into<String>) -> Self {
        Self(self.0.set_file_name(name))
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
        // The future may be polled on the app's main thread, which must keep
        // answering the system while the picker is up: wait on another one.
        Answer::spawn(|| pick(None)).await.map(FileHandle)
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
        // As pick_file: wait on another thread.
        let dialog = self.0;
        Answer::spawn(move || dialog.save_file()).await.map(FileHandle)
    }
}

/// What `run` returns on a thread of its own, as a future.
struct Answer<T>(std::sync::Arc<std::sync::Mutex<(Option<T>, Option<std::task::Waker>)>>);

impl<T: Send + 'static> Answer<T> {
    fn spawn(run: impl FnOnce() -> T + Send + 'static) -> Self {
        let slot = std::sync::Arc::new(std::sync::Mutex::new((None::<T>, None::<std::task::Waker>)));
        let answer = slot.clone();
        std::thread::spawn(move || {
            let value = run();
            let mut slot = answer.lock().unwrap();
            slot.0 = Some(value);
            if let Some(waker) = slot.1.take() {
                waker.wake();
            }
        });
        Self(slot)
    }
}

impl<T> std::future::Future for Answer<T> {
    type Output = T;
    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<T> {
        let mut slot = self.0.lock().unwrap();
        match slot.0.take() {
            Some(value) => std::task::Poll::Ready(value),
            None => {
                slot.1 = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        }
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
