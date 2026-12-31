//! Windows: the maximize button the app draws answers the system as a real
//! one, so hovering it opens the Snap Layouts flyout of Windows 11.
//!
//! The main window's procedure is subclassed: over the button the hit test
//! reports `HTMAXBUTTON`. The system then sends the button's presses as
//! non-client messages, so the click is handled here too, and the hover is
//! kept in [`maximize_hovered`] for the button's style. The same hit test
//! names the window's edges, so they resize it with the system's cursors
//! and snapping, as a framed window's do.
//!
//! Maximized, the window keeps one pixel of the monitor free (on the edge of an
//! auto-hidden taskbar, else at the bottom). A frameless window that covers the
//! whole monitor counts as full screen for Windows, which then switches how it
//! shows the window as it redraws (seen as flicker) and keeps an auto-hidden
//! taskbar from coming up.
//!
//! The main window's procedure also tells the press that brought the
//! application to the front from the others ([`crate::input::activation`]).

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::{cell::RefCell, collections::VecDeque};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MonitorFromWindow, ScreenToClient, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, RemoveWindowSubclass, SHAppBarMessage, SetWindowSubclass,
    ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, IsZoomed, PostMessageW, SetWindowPos, NCCALCSIZE_PARAMS, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WM_NCCALCSIZE, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT,
    HTMAXBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, SC_MAXIMIZE, SC_RESTORE, WM_NCDESTROY,
    WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE,
    WM_SYSCOMMAND, MINMAXINFO, WINDOWPOS, WM_GETMINMAXINFO, WM_WINDOWPOSCHANGING,
    GetForegroundWindow, GetWindowThreadProcessId, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
};

use super::geometry::{self, Edge, Rect};

/// The pointer is over the maximize button (the system's hit test says so).
static HOVERED: AtomicBool = AtomicBool::new(false);
/// Nothing of the app's (a dialog, a menu, a floating pallet) lies over the
/// maximize button, which may then answer as the system's.
static MAXIMIZE_FREE: AtomicBool = AtomicBool::new(true);
/// The window is subclassed: the system finds its edges.
static INSTALLED: AtomicBool = AtomicBool::new(false);
/// The app's UI scale (`f32` bits), on top of the monitor's DPI.
static UI_SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000);

thread_local! {
    /// The left press on its way to the main window activates the application.
    static ACTIVATING: Cell<bool> = const { Cell::new(false) };
}

const SUBCLASS_ID: usize = 0x0C5_717;
const SIZE_GUARD_ID: usize = 0x0C5_718;

/// The longest side, in pixels, the main window takes: what the graphics
/// device's drawing surface takes (larger, configuring the surface panics).
fn max_window_side() -> i32 {
    let side = ocs_render::scene::pipeline::MAX_SURFACE_SIDE.load(std::sync::atomic::Ordering::Relaxed);
    i32::try_from(side).unwrap_or(i32::MAX)
}

/// Whether a window of this process is in front: a palette of its own counts.
fn application_in_front() -> bool {
    let mut process = 0;
    // SAFETY: plain queries; without a window in front `process` stays 0.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
        process == GetCurrentProcessId()
    }
}

/// Keep the main window `hwnd` within [`max_window_side`] whoever sizes it,
/// and record which left presses activate the application; whether that worked.
pub fn guard_size(hwnd: isize) -> bool {
    // SAFETY: `hwnd` is the live main window on the UI thread that owns it.
    unsafe { SetWindowSubclass(hwnd as HWND, Some(size_guard), SIZE_GUARD_ID, 0) != 0 }
}

unsafe extern "system" fn size_guard(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        WM_WINDOWPOSCHANGING => {
            // SAFETY: lparam points at the system's WINDOWPOS for this call.
            let pos = unsafe { &mut *(lparam as *mut WINDOWPOS) };
            if pos.flags & SWP_NOSIZE == 0 {
                let side = max_window_side();
                pos.cx = pos.cx.min(side);
                pos.cy = pos.cy.min(side);
            }
        }
        WM_GETMINMAXINFO => {
            // SAFETY: hands the system's own arguments to the next procedure.
            let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            // SAFETY: lparam points at the system's MINMAXINFO for this call.
            let info = unsafe { &mut *(lparam as *mut MINMAXINFO) };
            let side = max_window_side();
            info.ptMaxTrackSize.x = info.ptMaxTrackSize.x.min(side);
            info.ptMaxTrackSize.y = info.ptMaxTrackSize.y.min(side);
            return result;
        }
        // Sent before the click activates the window, so the window in front
        // is still the one before it. The press itself follows.
        WM_MOUSEACTIVATE => ACTIVATING.set(
            ((lparam >> 16) & 0xFFFF) as u32 == WM_LBUTTONDOWN && !application_in_front(),
        ),
        WM_LBUTTONDOWN => crate::input::activation::record_press(ACTIVATING.take()),
        // SAFETY: removes this procedure from the window being destroyed.
        WM_NCDESTROY => unsafe {
            RemoveWindowSubclass(hwnd, Some(size_guard), SIZE_GUARD_ID);
        },
        _ => {}
    }
    // SAFETY: hands the message on to the next procedure.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

thread_local! {
    // iced may deliver several input events together after a slow redraw.
    // Keep their original Windows times and client positions in message order.
    static LEFT_PRESSES: RefCell<VecDeque<(iced::Point, iced::time::Instant)>> = RefCell::default();
}

fn record_left_press(hwnd: HWND, lparam: LPARAM) {
    use std::time::Duration;
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetMessageTime;
    // SAFETY: these queries read the clock, the current message and the live window DPI.
    let (age, dpi) = unsafe {
        (
            GetTickCount().wrapping_sub(GetMessageTime() as u32),
            GetDpiForWindow(hwnd),
        )
    };
    let scale = dpi as f32 / 96.0 * f32::from_bits(UI_SCALE.load(Ordering::Relaxed));
    if scale <= 0.0 {
        return;
    }
    let point = iced::Point::new(
        (lparam as i16) as f32 / scale,
        ((lparam >> 16) as i16) as f32 / scale,
    );
    let now = iced::time::Instant::now();
    let time = now
        .checked_sub(Duration::from_millis(age as u64))
        .unwrap_or(now);
    LEFT_PRESSES.with_borrow_mut(|presses| {
        if presses.len() == 16 {
            presses.pop_front();
        }
        presses.push_back((point, time));
    });
}

/// The corresponding native press when the drawing receives an iced mouse event.
pub fn take_left_press_time(position: iced::Point) -> Option<iced::time::Instant> {
    LEFT_PRESSES.with_borrow_mut(|presses| {
        let index = presses
            .iter()
            .position(|(p, _)| p.distance(position) <= 1.5)?;
        presses.drain(..=index).last().map(|(_, time)| time)
    })
}

#[cfg(test)]
#[test]
fn queued_presses_keep_native_times_in_order_after_a_redraw() {
    use iced::{Point, time::Instant};
    use std::time::Duration;

    let start = Instant::now();
    let later = start + Duration::from_millis(75);
    let point = Point::new(175., 228.);
    LEFT_PRESSES.with_borrow_mut(|presses| {
        presses.clear();
        // An unrelated press on the chrome, then two clicks in the canvas.
        presses.push_back((Point::ORIGIN, start));
        presses.push_back((point, start));
        presses.push_back((point, later));
    });
    assert_eq!(take_left_press_time(Point::new(175.5, 228.)), Some(start));
    assert_eq!(take_left_press_time(point), Some(later));
    assert_eq!(take_left_press_time(point), None);
    assert_eq!(take_left_press_time(Point::ORIGIN), None);
}

/// The UI scale the app draws at (its scale factor, without the DPI).
pub fn set_ui_scale(scale: f32) {
    UI_SCALE.store(scale.to_bits(), Ordering::Relaxed);
}

/// Whether the maximize button shows as hovered: the system, not iced,
/// tracks the pointer over it.
pub fn maximize_hovered() -> bool {
    HOVERED.load(Ordering::Relaxed)
}

/// Whether the maximize button may answer as the system's: nothing of the
/// app's lies over it (the view says so each time it is built).
pub fn set_maximize_free(free: bool) {
    MAXIMIZE_FREE.store(free, Ordering::Relaxed);
}

/// Whether the window is subclassed, so the system finds its edges; else
/// the app draws edges of its own.
pub fn installed() -> bool {
    INSTALLED.load(Ordering::Relaxed)
}

/// Subclass the main window `hwnd` (once); whether that worked.
pub fn install(hwnd: isize) -> bool {
    // SAFETY: `hwnd` is the live main window, handed over by winit on the
    // UI thread that owns it; the procedure is a plain function.
    let ok = unsafe { SetWindowSubclass(hwnd as HWND, Some(procedure), SUBCLASS_ID, 0) } != 0;
    INSTALLED.store(ok, Ordering::Relaxed);
    if ok {
        // A window maximized before this asks for its area again.
        let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: same live window; only recomputes its frame.
        unsafe { SetWindowPos(hwnd as HWND, std::ptr::null_mut(), 0, 0, 0, 0, flags) };
    }
    ok
}

/// The client area and the scale from logical to client pixels: the
/// monitor's DPI times the app's scale.
fn client_and_scale(hwnd: HWND) -> Option<(Rect, f32)> {
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: plain queries on a valid window handle.
    let dpi = unsafe {
        if GetClientRect(hwnd, &mut client) == 0 {
            return None;
        }
        GetDpiForWindow(hwnd)
    };
    let client = Rect {
        left: client.left,
        top: client.top,
        right: client.right,
        bottom: client.bottom,
    };
    Some((
        client,
        dpi as f32 / 96.0 * f32::from_bits(UI_SCALE.load(Ordering::Relaxed)),
    ))
}

/// The hit-test point in client pixels.
fn client_point(hwnd: HWND, lparam: LPARAM) -> Option<POINT> {
    let mut point = POINT {
        x: (lparam & 0xFFFF) as i16 as i32,
        y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
    };
    // SAFETY: converts a point for a valid window handle.
    (unsafe { ScreenToClient(hwnd, &mut point) } != 0).then_some(point)
}

/// The system's hit-test code for a point: an edge of a restored window,
/// the maximize button while nothing of the app's lies over it, else
/// `None` (the client area, which winit and iced handle).
fn hit(hwnd: HWND, point: POINT) -> Option<u32> {
    let (client, scale) = client_and_scale(hwnd)?;
    // SAFETY: plain query on a valid window handle.
    let restored = unsafe { IsZoomed(hwnd) } == 0;
    // The edges first: the top edge runs over the buttons.
    if restored {
        if let Some(edge) = geometry::edge(client, scale, point.x, point.y) {
            return Some(match edge {
                Edge::TopLeft => HTTOPLEFT,
                Edge::TopRight => HTTOPRIGHT,
                Edge::BottomLeft => HTBOTTOMLEFT,
                Edge::BottomRight => HTBOTTOMRIGHT,
                Edge::Left => HTLEFT,
                Edge::Right => HTRIGHT,
                Edge::Top => HTTOP,
                Edge::Bottom => HTBOTTOM,
            });
        }
    }
    (MAXIMIZE_FREE.load(Ordering::Relaxed)
        && geometry::maximize_button(client, scale).contains(point.x, point.y))
    .then_some(HTMAXBUTTON)
}

/// Light or dim the button: redraw, so its style reads the new state.
fn set_hovered(hwnd: HWND, hovered: bool) {
    if HOVERED.swap(hovered, Ordering::Relaxed) == hovered {
        return;
    }
    // SAFETY: valid window handle; the leave tracking ends with the window.
    unsafe {
        if hovered {
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE | TME_NONCLIENT,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
        }
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

/// Keeps one pixel of the monitor out of a maximized window's area `rect`
/// when the window would cover the whole monitor: on the edge of an
/// auto-hidden taskbar, else at the bottom.
fn leave_monitor_edge(hwnd: HWND, rect: &mut RECT) {
    // SAFETY: plain integers, for which all zeros is a valid value.
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    // SAFETY: valid window handle; `info` is sized for the call.
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    // SAFETY: `info` is writable and its size is set for the call.
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return;
    }
    let m = info.rcMonitor;
    if rect.left > m.left || rect.top > m.top || rect.right < m.right || rect.bottom < m.bottom {
        return;
    }
    let auto_hidden = |edge: u32| {
        // SAFETY: integers and a window handle that may be null, so all zeros is
        // a valid value.
        let mut bar: APPBARDATA = unsafe { std::mem::zeroed() };
        bar.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
        bar.uEdge = edge;
        bar.rc = m;
        // SAFETY: `bar` is sized and filled as the message asks.
        unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) != 0 }
    };
    match [ABE_TOP, ABE_LEFT, ABE_RIGHT].into_iter().find(|&e| auto_hidden(e)) {
        Some(ABE_TOP) => rect.top += 1,
        Some(ABE_LEFT) => rect.left += 1,
        Some(_) => rect.right -= 1,
        // A taskbar at the bottom, or none auto-hidden on this monitor.
        None => rect.bottom -= 1,
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let on_button = wparam == HTMAXBUTTON as WPARAM;
    match msg {
        windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN
        | windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK => {
            record_left_press(hwnd, lparam)
        }
        windows_sys::Win32::UI::WindowsAndMessaging::WM_KILLFOCUS => {
            LEFT_PRESSES.with_borrow_mut(VecDeque::clear)
        }
        // winit sizes the maximized window to the work area first.
        // SAFETY: plain query on the window this message is for.
        WM_NCCALCSIZE if wparam != 0 && unsafe { IsZoomed(hwnd) } != 0 => {
            // SAFETY: hands the system's own arguments to the next procedure.
            let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            // SAFETY: with a non-zero wparam, lparam points at the system's
            // NCCALCSIZE_PARAMS for this call.
            let params = unsafe { &mut *(lparam as *mut NCCALCSIZE_PARAMS) };
            leave_monitor_edge(hwnd, &mut params.rgrc[0]);
            return result;
        }
        WM_NCHITTEST => {
            if let Some(code) = client_point(hwnd, lparam).and_then(|point| hit(hwnd, point)) {
                set_hovered(hwnd, code == HTMAXBUTTON);
                return code as LRESULT;
            }
            set_hovered(hwnd, false);
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if on_button => return 0,
        WM_NCLBUTTONUP if on_button => {
            // SAFETY: valid window handle; the command is the system's own.
            let command = if unsafe { IsZoomed(hwnd) } != 0 {
                SC_RESTORE
            } else {
                SC_MAXIMIZE
            };
            // SAFETY: posting to the window this message is for takes no pointers.
            unsafe { PostMessageW(hwnd, WM_SYSCOMMAND, command as WPARAM, 0) };
            return 0;
        }
        WM_NCMOUSELEAVE => set_hovered(hwnd, false),
        // As Microsoft asks: the subclass goes before the window does.
        WM_NCDESTROY => {
            INSTALLED.store(false, Ordering::Relaxed);
            // SAFETY: removes this procedure from the window being destroyed.
            unsafe { RemoveWindowSubclass(hwnd, Some(procedure), SUBCLASS_ID) };
        }
        _ => {}
    }
    // SAFETY: hands every other message to the next procedure (winit's).
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
