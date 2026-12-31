//! Trackpad gestures and scroll-device provenance.
//!
//! A two-finger scroll reaches the app as an iced scroll delta, so panning
//! with it is decided in the viewport (see `scroll_intent`). However, iced
//! drops the scroll phase that winit receives from AppKit, and smooth-scrolling
//! mice (such as a Logitech MX Master with Logi Options+) also report precise
//! pixel deltas on macOS. A local AppKit `ScrollWheel` event monitor therefore
//! inspects `phase` and `momentumPhase` synchronously before winit dispatches
//! the event and records whether the scroll came from a touch gesture or a
//! mouse wheel.
//!
//! A pinch does not reach iced at all: winit reports it as
//! `WindowEvent::PinchGesture`, and iced's winit layer converts only the
//! window events it has an iced equivalent for — a gesture is not one of them,
//! so it is dropped before the app ever sees it. The pinch is therefore read
//! straight from AppKit with a local event monitor and handed to the app
//! through an iced subscription, the same shape the SpaceMouse bridge uses.

/// Device provenance of the most recent native scroll event, when the platform
/// exposes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollSource {
    /// The platform does not report scroll phases, or no native scroll event
    /// has been observed yet (such as in headless unit tests).
    #[default]
    Unknown,
    /// A touch/trackpad scroll gesture (`phase` or `momentumPhase` is active on
    /// macOS).
    Gesture,
    /// A mouse wheel scroll with no gesture phase (`phase` and `momentumPhase`
    /// are both `None` on macOS), including smooth-scrolling mice that emit
    /// pixel deltas.
    Wheel,
}

/// Classify a macOS `ScrollWheel` event from whether its gesture `phase` or
/// inertia `momentumPhase` is non-empty.
pub const fn classify_scroll_phases(has_phase: bool, has_momentum_phase: bool) -> ScrollSource {
    if has_phase || has_momentum_phase {
        ScrollSource::Gesture
    } else {
        ScrollSource::Wheel
    }
}

/// Provenance of the most recent scroll event observed by the platform monitor.
///
/// Always returns [`ScrollSource::Unknown`] off macOS (and on macOS before any
/// native `ScrollWheel` event has been delivered).
pub fn last_scroll_source() -> ScrollSource {
    #[cfg(target_os = "macos")]
    {
        appkit::last_scroll_source()
    }
    #[cfg(not(target_os = "macos"))]
    {
        ScrollSource::Unknown
    }
}

/// Magnification deltas from a pinch, positive meaning zoom in.
///
/// Never fires off macOS: there is no pinch gesture to read.
pub fn subscription() -> iced::Subscription<f32> {
    #[cfg(target_os = "macos")]
    {
        appkit::subscription()
    }
    #[cfg(not(target_os = "macos"))]
    {
        iced::Subscription::none()
    }
}

#[cfg(target_os = "macos")]
mod appkit {
    use super::{classify_scroll_phases, ScrollSource};
    use iced::futures::{channel::mpsc, Stream};
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::sync::{Mutex, OnceLock, PoisonError};

    const SOURCE_UNKNOWN: u8 = 0;
    const SOURCE_GESTURE: u8 = 1;
    const SOURCE_WHEEL: u8 = 2;

    /// Provenance of the latest `ScrollWheel` event seen by the AppKit monitor.
    ///
    /// Stored as a single atomic rather than a queue: AppKit calls the local
    /// monitor synchronously on the main thread before `NSView::scrollWheel:`,
    /// and a queue would drift whenever an event has zero delta (`MayBegin` /
    /// `Ended`) or targets a widget other than the drawing viewport.
    static LAST_SCROLL_SOURCE: AtomicU8 = AtomicU8::new(SOURCE_UNKNOWN);

    pub(super) fn last_scroll_source() -> ScrollSource {
        match LAST_SCROLL_SOURCE.load(Ordering::Relaxed) {
            SOURCE_GESTURE => ScrollSource::Gesture,
            SOURCE_WHEEL => ScrollSource::Wheel,
            _ => ScrollSource::Unknown,
        }
    }

    fn record_scroll_source(source: ScrollSource) {
        let raw = match source {
            ScrollSource::Unknown => SOURCE_UNKNOWN,
            ScrollSource::Gesture => SOURCE_GESTURE,
            ScrollSource::Wheel => SOURCE_WHEEL,
        };
        LAST_SCROLL_SOURCE.store(raw, Ordering::Relaxed);
    }

    /// The subscription's output, parked where the event monitor — which runs
    /// on the main thread, outside iced — can push into it. `None` until the
    /// subscription is first built, and replaced if iced ever rebuilds it.
    static SINK: OnceLock<Mutex<Option<mpsc::Sender<f32>>>> = OnceLock::new();

    pub(super) fn subscription() -> iced::Subscription<f32> {
        install_monitor();
        iced::Subscription::run_with(SinkId, stream)
    }

    /// Distinguishes this subscription; the value never changes, so the stream
    /// stays alive across updates.
    #[derive(Hash)]
    struct SinkId;

    fn stream(_: &SinkId) -> impl Stream<Item = f32> + use<> {
        iced::stream::channel(64, |output| async move {
            sink()
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .replace(output);
            // Park forever: the app holds the live channel through `SINK`, so
            // returning here would retire the subscription that feeds it.
            std::future::pending::<()>().await;
        })
    }

    fn sink() -> &'static Mutex<Option<mpsc::Sender<f32>>> {
        SINK.get_or_init(|| Mutex::new(None))
    }

    /// Hand one magnification to the app. A full channel means the app is
    /// thousands of events behind, so dropping the event is the right failure.
    fn publish(magnification: f32) {
        if let Some(slot) = SINK.get() {
            let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(sender) = slot.as_mut() {
                let _ = sender.try_send(magnification);
            }
        }
    }

    fn install_monitor() {
        use block2::RcBlock;
        use objc2_app_kit::{NSEvent, NSEventMask, NSEventPhase};
        use std::ptr::NonNull;
        use std::sync::Once;

        static INSTALL: Once = Once::new();
        // AppKit wants local monitors installed on the main thread, which is
        // where iced builds subscriptions. The blocks themselves also run
        // there, during AppKit's own dispatch, and only touch the sink or an
        // atomic — never app state.
        INSTALL.call_once(|| {
            let magnify_block = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
                // SAFETY: AppKit owns the event for the length of this call,
                // and this monitor only receives `NSEventMask::Magnify` events.
                let magnification = unsafe { event.as_ref().magnification() } as f32;
                publish(magnification);
                // Pass the event along untouched; the pinch is not consumed.
                event.as_ptr()
            });

            let scroll_block = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
                // SAFETY: AppKit owns the event for the length of this call,
                // and this monitor only receives `NSEventMask::ScrollWheel`
                // events, for which `phase` and `momentumPhase` are valid.
                let (phase, momentum) = unsafe {
                    let ev = event.as_ref();
                    (ev.phase(), ev.momentumPhase())
                };
                record_scroll_source(classify_scroll_phases(
                    phase != NSEventPhase::None,
                    momentum != NSEventPhase::None,
                ));
                // Pass the event along untouched; winit still converts the delta.
                event.as_ptr()
            });

            // The monitor tokens are deliberately dropped: the monitors stay
            // active for the process lifetime, and releasing the token does
            // not uninstall a monitor (`removeMonitor` does).
            // SAFETY: Called once on the main thread during subscription setup;
            // `RcBlock` keeps each handler alive while AppKit retains it.
            unsafe {
                NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                    NSEventMask::Magnify,
                    &magnify_block,
                );
                NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                    NSEventMask::ScrollWheel,
                    &scroll_block,
                );
            };
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{classify_scroll_phases, ScrollSource};

    #[test]
    fn phase_classification_distinguishes_trackpad_gestures_from_mouse_wheels() {
        assert_eq!(classify_scroll_phases(false, false), ScrollSource::Wheel);
        assert_eq!(classify_scroll_phases(true, false), ScrollSource::Gesture);
        assert_eq!(classify_scroll_phases(false, true), ScrollSource::Gesture);
        assert_eq!(classify_scroll_phases(true, true), ScrollSource::Gesture);
    }
}
