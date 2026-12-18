//! The macOS host of the NavLib adapter. 3DxWare for macOS installs the same
//! NavLib API as on Windows, in a system framework.
use super::*;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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

/// The client framework sends the device axes only while NavLib is
/// inactive, so NavLib is inactive on planar views.
pub(super) const NAVLIB_ON_PLANAR_VIEWS: bool = false;

type MessageHandler = unsafe extern "C" fn(u32, u32, *mut c_void);
type DeviceHandler = unsafe extern "C" fn(u32);
type SetHandlers = unsafe extern "C" fn(MessageHandler, DeviceHandler, DeviceHandler, bool) -> i16;
type Register = unsafe extern "C" fn(u32, *const u8, u16, u32) -> u16;
type Unregister = unsafe extern "C" fn(u16);
type Cleanup = unsafe extern "C" fn();
type Control = unsafe extern "C" fn(u16, u32, i32, *mut i32) -> i16;

/// `kConnexionMsgDeviceState`, `kConnexionCmdHandleAxis`,
/// `kConnexionClientModeTakeOver` and `kConnexionMaskAxis` in ConnexionClient.h.
const DEVICE_STATE: u32 = 0x3364_5352;
const HANDLE_AXIS: u16 = 3;
const TAKE_OVER: u16 = 1;
const AXES: u32 = 0x3F00;
/// `kConnexionCtlActivateClient` in ConnexionClient.h.
const ACTIVATE_CLIENT: u32 = 0x3364_6163;

/// `ConnexionDeviceState`; the header packs it to 2 bytes.
#[repr(C, packed(2))]
#[derive(Clone, Copy)]
struct DeviceState {
    version: u16,
    client: u16,
    command: u16,
    param: i16,
    value: i32,
    time: u64,
    report: [u8; 8],
    buttons8: u16,
    axis: [i16; 6],
    address: u16,
    buttons: u32,
}

/// The client framework's handlers take no context, so the bridge they feed
/// and the device count are process-wide.
static READER: Mutex<Option<Arc<Mutex<Bridge>>>> = Mutex::new(None);
static DEVICES: AtomicUsize = AtomicUsize::new(0);
/// Whether the driver accepted the reader, so that `DEVICES` counts.
static SIGNED_IN: AtomicBool = AtomicBool::new(false);
/// The registered client and the call that activates it, while the reader
/// runs. The lock is held during the call, so the library stays loaded.
static CLIENT: Mutex<Option<(Control, u16)>> = Mutex::new(None);

/// Keeps the client for [`claim_device`]. The driver gives 0 to a client that
/// it refuses.
fn set_client(control: Option<Control>, client: u16) {
    *CLIENT.lock().unwrap() = control.filter(|_| client != 0).map(|c| (c, client));
}

/// Asks the driver to send the axes to the reader. After NavLib goes inactive,
/// the driver sends them to no client until the application comes to the front
/// again. The header describes this message for clients with the manual
/// signature, but it activates this client too. Returns false while there is no
/// client to ask for.
pub(super) fn claim_device() -> bool {
    let client = CLIENT.lock().unwrap();
    let Some((control, id)) = *client else {
        return false;
    };
    let mut result = 0;
    // SAFETY: the reader clears CLIENT before it unloads the library, and the
    // lock is held for the call. The result pointer is valid for the call.
    let error = unsafe { control(id, ACTIVATE_CLIENT, 0, &mut result) };
    if error != 0 {
        log::debug!("SpaceMouse: the driver did not activate the axis client ({error})");
    }
    true
}

/// Reads the device axes for planar views through 3DxWare's client
/// framework. Reading the HID device directly needs the Input Monitoring
/// permission; the client framework does not.
pub(super) struct AxisReader {
    unregister: Unregister,
    cleanup: Cleanup,
    client: u16,
    _library: libloading::Library,
}
impl AxisReader {
    fn start(shared: Arc<Mutex<Bridge>>) -> Result<Self, String> {
        // SAFETY: loading runs the framework's initializers; the absolute
        // path names the system framework that 3DxWare installs.
        let library = unsafe {
            libloading::Library::new(
                "/Library/Frameworks/3DconnexionClient.framework/3DconnexionClient",
            )
        }
        .map_err(|e| e.to_string())?;
        // SAFETY: the types follow ConnexionClientAPI.h.
        let (set_handlers, register, unregister, cleanup) = unsafe {
            (
                *library
                    .get::<SetHandlers>(b"SetConnexionHandlers\0")
                    .map_err(|e| e.to_string())?,
                *library
                    .get::<Register>(b"RegisterConnexionClient\0")
                    .map_err(|e| e.to_string())?,
                *library
                    .get::<Unregister>(b"UnregisterConnexionClient\0")
                    .map_err(|e| e.to_string())?,
                *library
                    .get::<Cleanup>(b"CleanupConnexionHandlers\0")
                    .map_err(|e| e.to_string())?,
            )
        };
        *READER.lock().unwrap() = Some(shared);
        DEVICES.store(0, Ordering::Release);
        // From here, Drop undoes a start that fails, so that the next one can
        // succeed.
        let mut reader = Self {
            unregister,
            cleanup,
            client: 0,
            _library: library,
        };
        // The framework calls the handlers on a thread of its own, so no run
        // loop is needed.
        // SAFETY: the handlers stay valid while the library is loaded, and
        // Drop removes them before it unloads.
        let error = unsafe { set_handlers(message, added, removed, true) };
        if error != 0 {
            return Err(format!("SetConnexionHandlers failed ({error})"));
        }
        // Take-over mode is the one that sends the axes. The mask leaves the
        // buttons to the driver. The name is a Pascal string.
        // SAFETY: the name is a valid Pascal string for the call.
        reader.client = unsafe { register(0, b"\x0fOpen CAD Studio".as_ptr(), TAKE_OVER, AXES) };
        if reader.client == 0 {
            return Err("the driver refused the axis client".to_owned());
        }
        // SAFETY: the type follows ConnexionClientAPI.h.
        let control = unsafe { reader._library.get::<Control>(b"ConnexionClientControl\0") }
            .map(|control| *control)
            .inspect_err(|e| log::debug!("SpaceMouse: no client control: {e}"))
            .ok();
        set_client(control, reader.client);
        SIGNED_IN.store(true, Ordering::Release);
        Ok(reader)
    }
}
impl Drop for AxisReader {
    fn drop(&mut self) {
        SIGNED_IN.store(false, Ordering::Release);
        set_client(None, 0);
        // SAFETY: the client and handlers belong to this reader.
        unsafe {
            if self.client != 0 {
                (self.unregister)(self.client);
            }
            (self.cleanup)();
        }
        *READER.lock().unwrap() = None;
    }
}

unsafe extern "C" fn message(_product: u32, kind: u32, argument: *mut c_void) {
    if kind != DEVICE_STATE || argument.is_null() {
        return;
    }
    // SAFETY: for kConnexionMsgDeviceState the argument is a ConnexionDeviceState.
    let state = unsafe { argument.cast::<DeviceState>().read_unaligned() };
    if state.command != HANDLE_AXIS {
        return;
    }
    let Some(shared) = READER.lock().unwrap().clone() else {
        return;
    };
    let axes = state.axis;
    let Ok(mut bridge) = shared.lock() else {
        return;
    };
    // The driver repeats the axes while the cap is held, as Raw Input does.
    bridge.planar_input(|pan| {
        pan.set_axes(axes, false);
        true
    });
}

unsafe extern "C" fn added(_product: u32) {
    DEVICES.fetch_add(1, Ordering::AcqRel);
}

unsafe extern "C" fn removed(_product: u32) {
    // The framework calls the added and removed handlers on one thread.
    if DEVICES.load(Ordering::Acquire) > 0 {
        DEVICES.fetch_sub(1, Ordering::AcqRel);
    }
    let Some(shared) = READER.lock().unwrap().clone() else {
        return;
    };
    let Ok(mut bridge) = shared.lock() else {
        return;
    };
    bridge.pan.clear();
    bridge.wake();
}

/// The thread that owns the axis reader. The sign-in can wait seconds for the
/// driver, which must not hold up the app, and the framework wants the start
/// and the stop on one thread.
struct AxisThread {
    stop: Arc<AtomicBool>,
    wake: Wake,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl AxisThread {
    /// Calls `open` every `retry` until it gives a reader, because the driver
    /// can start after the app. Keeps the reader until the value drops.
    fn start<R>(
        retry: Duration,
        mut open: impl FnMut() -> Result<R, String> + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let wake = Wake(Arc::default());
        let (stopped, waiting) = (stop.clone(), wake.clone());
        let thread = std::thread::Builder::new()
            .name("spacemouse-pan".into())
            .spawn(move || {
                let mut reader = None;
                while !stopped.load(Ordering::Acquire) {
                    if reader.is_none() {
                        reader = open()
                            .inspect_err(|e| log::debug!("SpaceMouse: no axis reader: {e}"))
                            .ok();
                    }
                    waiting.wait(retry);
                }
            })
            .ok();
        Self { stop, wake, thread }
    }
}
impl Drop for AxisThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.wake.signal();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Starts the reader of the device axes for planar views. It stops when the
/// returned value drops. Without the client framework, planar views do not
/// pan and NavLib alone reports the device.
pub(super) fn start_axis_reader(shared: Arc<Mutex<Bridge>>) -> impl Sized {
    AxisThread::start(Duration::from_secs(5), move || {
        AxisReader::start(shared.clone())
    })
}

/// Whether a device is connected, from the client framework's added and
/// removed notices. Until the driver accepts the reader, NavLib's answer stands.
pub(super) fn connected() -> Result<bool, String> {
    if !SIGNED_IN.load(Ordering::Acquire) {
        return Ok(true);
    }
    Ok(DEVICES.load(Ordering::Acquire) > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// The reader's state is process-wide, so its tests run one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn state(command: u16, axis: [i16; 6]) -> DeviceState {
        DeviceState {
            version: 0x6d33,
            client: 0,
            command,
            param: 0,
            value: 0,
            time: 0,
            report: [0; 8],
            buttons8: 0,
            axis,
            address: 0,
            buttons: 0,
        }
    }
    fn send(kind: u32, mut state: DeviceState) {
        // SAFETY: the argument is a live DeviceState, as the framework sends.
        unsafe { message(0, kind, (&mut state as *mut DeviceState).cast()) };
    }
    fn reading(view: View) -> Service {
        let service = Service::default();
        service.sync(Some(view), true);
        *READER.lock().unwrap() = Some(service.0.clone());
        DEVICES.store(0, Ordering::Release);
        SIGNED_IN.store(true, Ordering::Release);
        service
    }
    fn panning(service: &Service) -> bool {
        service.0.lock().unwrap().pan.moving(true, false)
    }

    #[test]
    fn device_state_matches_the_packed_header_layout() {
        assert_eq!(std::mem::size_of::<DeviceState>(), 48);
        assert_eq!(std::mem::offset_of!(DeviceState, time), 12);
        assert_eq!(std::mem::offset_of!(DeviceState, axis), 30);
    }

    #[test]
    fn client_axes_pan_a_focused_2d_view_until_the_device_is_removed() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let service = reading(super::super::tests::view());
        // SAFETY: the notice takes no pointer.
        unsafe { added(0) };
        assert_eq!(connected(), Ok(true));
        send(DEVICE_STATE, state(HANDLE_AXIS, [350, 0, 0, 0, 0, 0]));
        assert!(panning(&service));
        // SAFETY: the notice takes no pointer.
        unsafe { removed(0) };
        assert!(!panning(&service));
        assert_eq!(connected(), Ok(false));
        *READER.lock().unwrap() = None;
    }

    #[test]
    fn buttons_other_messages_and_3d_views_do_not_pan() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let service = reading(super::super::tests::view());
        send(DEVICE_STATE, state(2, [350, 0, 0, 0, 0, 0]));
        send(0x3364_5043, state(HANDLE_AXIS, [350, 0, 0, 0, 0, 0]));
        assert!(!panning(&service));
        let mut orbit = super::super::tests::view();
        orbit.rotate = true;
        let service = reading(orbit);
        send(DEVICE_STATE, state(HANDLE_AXIS, [350, 0, 0, 0, 0, 0]));
        assert!(!panning(&service));
        *READER.lock().unwrap() = None;
    }

    #[test]
    fn a_push_from_rest_and_its_release_wake_the_app_and_a_cap_at_rest_does_not() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let service = reading(super::super::tests::view());
        let (wake, mut woken) = iced::futures::channel::mpsc::channel(4);
        service.0.lock().unwrap().wake = Some(wake);
        let mut wakes = |axis| {
            send(DEVICE_STATE, state(HANDLE_AXIS, axis));
            woken.try_recv().is_ok()
        };
        assert!(!wakes([0; 6]));
        assert!(wakes([350, 0, 0, 0, 0, 0]));
        assert!(wakes([0; 6]));
        assert!(!wakes([0; 6]));
        *READER.lock().unwrap() = None;
    }

    #[test]
    fn an_unfocused_or_paused_view_does_not_pan() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let service = reading(super::super::tests::view());
        service.sync(Some(super::super::tests::view()), false);
        send(DEVICE_STATE, state(HANDLE_AXIS, [350, 0, 0, 0, 0, 0]));
        assert!(!panning(&service));
        let mut paused = super::super::tests::view();
        paused.motion_enabled = false;
        let service = reading(paused);
        send(DEVICE_STATE, state(HANDLE_AXIS, [350, 0, 0, 0, 0, 0]));
        assert!(!panning(&service));
        *READER.lock().unwrap() = None;
    }

    #[test]
    fn without_a_signed_in_reader_navlib_reports_the_device() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let _service = reading(super::super::tests::view());
        assert_eq!(connected(), Ok(false));
        // A sign-in that waits for the driver has no devices yet.
        SIGNED_IN.store(false, Ordering::Release);
        assert_eq!(connected(), Ok(true));
        *READER.lock().unwrap() = None;
    }

    /// The calls that reached the fake driver: client, message, parameter.
    static CLAIMS: Mutex<Vec<(u16, u32, i32)>> = Mutex::new(Vec::new());
    unsafe extern "C" fn record(client: u16, message: u32, param: i32, _: *mut i32) -> i16 {
        CLAIMS.lock().unwrap().push((client, message, param));
        0
    }

    #[test]
    fn claiming_the_device_activates_the_registered_client() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        CLAIMS.lock().unwrap().clear();
        *CLIENT.lock().unwrap() = Some((record, 7));
        assert!(claim_device());
        *CLIENT.lock().unwrap() = None;
        assert_eq!(*CLAIMS.lock().unwrap(), [(7, 0x3364_6163, 0)]);
    }

    #[test]
    fn a_stopped_or_refused_reader_does_not_call_the_driver() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        CLAIMS.lock().unwrap().clear();
        *CLIENT.lock().unwrap() = Some((record, 7));
        set_client(Some(record), 0);
        assert!(!claim_device());
        set_client(None, 7);
        assert!(!claim_device());
        assert!(CLAIMS.lock().unwrap().is_empty());
    }

    /// The driver's helper can start after the app.
    #[test]
    fn the_reader_starts_again_until_the_driver_answers_and_then_stays() {
        struct Reader(Arc<AtomicUsize>);
        impl Drop for Reader {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let (tries, drops) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (tried, dropped) = (tries.clone(), drops.clone());
        let thread = AxisThread::start(Duration::from_millis(1), move || {
            if tried.fetch_add(1, Ordering::SeqCst) < 2 {
                return Err("no driver".to_owned());
            }
            Ok(Reader(dropped.clone()))
        });
        let start = Instant::now();
        while tries.load(Ordering::SeqCst) < 3 && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(1));
        }
        // Time for more tries, if the thread made them.
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(tries.load(Ordering::SeqCst), 3);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        drop(thread);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn starting_the_reader_does_not_wait_for_the_driver() {
        let start = Instant::now();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let thread = AxisThread::start(Duration::from_secs(5), move || {
            let _ = held.recv_timeout(Duration::from_secs(5));
            Err::<(), _>("no driver".to_owned())
        });
        assert!(start.elapsed() < Duration::from_secs(1));
        release.send(()).unwrap();
        drop(thread);
        assert!(start.elapsed() < Duration::from_secs(4));
    }

    #[test]
    #[ignore = "requires an installed, running 3DxWare driver"]
    fn the_installed_driver_accepts_the_reader_again_after_it_stops() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        for _ in 0..2 {
            let reader = AxisReader::start(Service::default().0.clone()).unwrap();
            assert_ne!(reader.client, 0);
            assert!(claim_device());
            drop(reader);
            assert!(!claim_device());
            assert_eq!(connected(), Ok(true));
        }
    }

    #[test]
    fn a_signal_from_another_thread_ends_the_wait_at_once() {
        let wake = Wake::new().unwrap();
        let other = wake.clone();
        std::thread::spawn(move || other.signal()).join().unwrap();
        let start = Instant::now();
        wake.wait(Duration::from_secs(5));
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_wait_consumes_the_signal_and_the_next_wait_times_out() {
        let wake = Wake::new().unwrap();
        wake.signal();
        wake.wait(Duration::from_secs(5));
        let start = Instant::now();
        wake.wait(Duration::from_millis(50));
        assert!(start.elapsed() >= Duration::from_millis(50));
    }
}
