//! The Windows host of the NavLib adapter: the platform parts that `navlib.rs`
//! uses. Another platform gives the same names in its own host file.
use super::*;

/// Wakes the SDK thread. On Windows the wait also dispatches the messages of
/// the windows that NavLib owns on that thread.
pub(super) use super::worker::Wake;

/// Raw Input reads the device axes for planar views while NavLib stays
/// active.
pub(super) const NAVLIB_ON_PLANAR_VIEWS: bool = true;

/// Loads the installed 3DxWare NavLib runtime.
pub(super) fn load_library() -> Result<libloading::Library, String> {
    // SAFETY: loading runs the DLL's initializers. The search covers only
    // the Windows system directory, never a drawing's folder.
    unsafe { libloading::os::windows::Library::load_with_flags("TDxNavLib.dll", 0x00000800) }
        .map(Into::into)
        .map_err(|_| "Install or start 3DxWare, then reconnect your SpaceMouse.".to_owned())
}

/// Starts the reader of the device axes for planar views. It stops when the
/// returned value drops.
pub(super) fn start_axis_reader(shared: Arc<Mutex<Bridge>>) -> impl Sized {
    super::raw_input::Listener::start(shared)
}

/// Raw Input needs no claim: it reads the device beside NavLib.
pub(super) fn claim_device() -> bool {
    true
}

/// Whether a device is connected, read from the hardware. NavLib alone can
/// report a device that is no longer there.
pub(super) fn connected() -> Result<bool, String> {
    super::raw_input::connected()
}
