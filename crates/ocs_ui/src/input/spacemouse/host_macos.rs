//! The macOS host of the NavLib adapter. 3DxWare for macOS installs the same
//! NavLib API as on Windows, in a system framework.
use super::*;
use std::sync::Condvar;
use std::time::Duration;

/// Wakes the SDK thread. NavLib on macOS calls the accessors on its own
/// threads and needs no run loop, so a plain wait is enough.
#[derive(Clone)]
pub(super) struct Wake(Arc<(Mutex<bool>, Condvar)>);
impl Wake {
    pub fn new() -> Result<Self, std::io::Error> {
        Ok(Self(Arc::new((Mutex::new(false), Condvar::new()))))
    }
    pub fn signal(&self) {
        let (signalled, condvar) = &*self.0;
        *signalled.lock().unwrap() = true;
        condvar.notify_one();
    }
    pub fn wait(&self, timeout: Duration) {
        let (signalled, condvar) = &*self.0;
        let guard = signalled.lock().unwrap();
        let (mut guard, _) = condvar
            .wait_timeout_while(guard, timeout, |signalled| !*signalled)
            .unwrap();
        *guard = false;
    }
}

/// Loads the installed 3DxWare NavLib runtime.
pub(super) fn load_library() -> Result<libloading::Library, String> {
    // SAFETY: loading runs the framework's initializers. The absolute path
    // names the system framework that 3DxWare installs, never a drawing's
    // folder.
    unsafe {
        libloading::Library::new(
            "/Library/Frameworks/3DconnexionNavlib.framework/3DconnexionNavlib",
        )
    }
    .map_err(|_| "Install or start 3DxWare, then reconnect your SpaceMouse.".to_owned())
}

/// No reader of the device axes yet: planar views do not pan on macOS.
pub(super) fn start_axis_reader(_shared: Arc<Mutex<Bridge>>) -> impl Sized {}

/// No hardware reader yet, so NavLib's answer stands.
pub(super) fn connected() -> Result<bool, String> {
    Ok(true)
}
