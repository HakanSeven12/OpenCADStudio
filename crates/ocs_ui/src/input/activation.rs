//! Whether a left press is the click that brought the application to the front.
//!
//! winit accepts the first mouse on macOS, so the click that activates the
//! application also reaches its widgets as an ordinary press. In the drawing
//! that press started a selection box or answered a point prompt. winit does
//! not say which press it was, so a local AppKit monitor classifies each left
//! press before winit dispatches it. Windows passes the activating click on
//! as well; there the main window's procedure classifies it
//! (`title_bar::windows`).
//!
//! Focus events cannot tell: they reach the application after the press
//! message, and a click that goes from a palette's own window to the drawing
//! changes the focus too, but must still work in the drawing.

use std::cell::Cell;

thread_local! {
    /// The latest left press activated the application. AppKit calls the
    /// monitor on the main thread, where iced also updates the widgets.
    static LAST_PRESS_ACTIVATED: Cell<bool> = const { Cell::new(false) };
}

/// Whether a press made at `pressed_at` activated the application. AppKit can
/// deliver the press before or after the activation it causes: before, the
/// application is not `active` yet; after, the press is the older of the two.
/// Times are seconds since the system started.
pub fn press_activates(active: bool, pressed_at: f64, activated_at: f64) -> bool {
    !active || pressed_at < activated_at
}

/// Whether the latest left press only brought the application to the front.
/// Always false off macOS and Windows.
pub fn last_press_activated() -> bool {
    LAST_PRESS_ACTIVATED.get()
}

/// Records what the latest left press was.
pub fn record_press(activated: bool) {
    LAST_PRESS_ACTIVATED.set(activated);
}

/// Starts to watch left presses. Call it on the main thread; later calls do
/// nothing. Does nothing off macOS (on Windows the main window's procedure
/// watches them).
pub fn watch_presses() {
    #[cfg(target_os = "macos")]
    appkit::install();
}

#[cfg(target_os = "macos")]
mod appkit {
    use block2::RcBlock;
    use objc2_app_kit::{
        NSApplication, NSApplicationDidBecomeActiveNotification, NSEvent, NSEventMask,
    };
    use objc2_foundation::{MainThreadMarker, NSNotification, NSNotificationCenter, NSProcessInfo};
    use std::cell::Cell;
    use std::ptr::NonNull;

    thread_local! {
        static INSTALLED: Cell<bool> = const { Cell::new(false) };
        /// When the application last became active, on the clock of
        /// `NSEvent::timestamp`.
        static ACTIVATED_AT: Cell<f64> = const { Cell::new(f64::NEG_INFINITY) };
    }

    pub(super) fn install() {
        // Headless tests build the subscriptions off the main thread.
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if INSTALLED.replace(true) {
            return;
        }
        let activated = RcBlock::new(|_: NonNull<NSNotification>| {
            // SAFETY: a plain read of the system uptime.
            ACTIVATED_AT.set(unsafe { NSProcessInfo::processInfo().systemUptime() });
        });
        let pressed = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit owns the event for the length of this call and
            // runs the monitor on the main thread.
            let (active, pressed_at) = unsafe {
                (
                    NSApplication::sharedApplication(mtm).isActive(),
                    event.as_ref().timestamp(),
                )
            };
            super::record_press(super::press_activates(
                active,
                pressed_at,
                ACTIVATED_AT.get(),
            ));
            // Pass the event along untouched: buttons and palettes still
            // take the activating click.
            event.as_ptr()
        });
        // The tokens are dropped on purpose: AppKit keeps the observer and the
        // monitor until they are removed, and both last as long as the process.
        // SAFETY: called once on the main thread; AppKit retains the blocks.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSApplicationDidBecomeActiveNotification),
                None,
                None,
                &activated,
            );
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::LeftMouseDown,
                &pressed,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::press_activates;

    #[test]
    fn only_the_press_that_activates_the_application_counts() {
        // Delivered before the activation it causes.
        assert!(press_activates(false, 10.0, 5.0));
        // Delivered after it, but made before it.
        assert!(press_activates(true, 10.0, 10.2));
        // A later press, however soon: also the first one after Cmd+Tab.
        assert!(!press_activates(true, 10.3, 10.2));
        // Never activated since the watch began, and active.
        assert!(!press_activates(true, 10.0, f64::NEG_INFINITY));
    }
}
