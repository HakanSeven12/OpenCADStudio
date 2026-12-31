//! Shared performance trace for terminal output and the in-app `PERF` panel.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

const MAX_LINES: usize = 2_000;
/// Diagnostic marker lines (gesture clears, drag tracking, press/release
/// bookends) survive ring eviction in their own small ring: an idle drawing
/// floods the main ring in under a minute, and a reproduction the user makes
/// minutes later must still be in the copy.
const MAX_DIAGNOSTIC_LINES: usize = 240;

/// The frames that took longest to draw, longest first: they are what a
/// report of a stutter needs, and the ring is overwritten within seconds.
const MAX_SLOW_FRAMES: usize = 10;
static SLOW_FRAMES: Mutex<Vec<(f64, String)>> = Mutex::new(Vec::new());
/// The frames that a pan or zoom waited for longest: they show a step that is
/// slow outside the drawing itself, which [`SLOW_FRAMES`] can't.
static LATE_FRAMES: Mutex<Vec<(f64, String)>> = Mutex::new(Vec::new());

static UI_ENABLED: AtomicBool = AtomicBool::new(false);
static ENV_ENABLED: OnceLock<bool> = OnceLock::new();
static LINES: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
static DIAGNOSTIC_LINES: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
static POINTER_MOVES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static LAST_POINTER_MOVE: Mutex<Option<iced::time::Instant>> = Mutex::new(None);
static FIRST_POINTER_MOVE: Mutex<Option<iced::time::Instant>> = Mutex::new(None);
static SCROLL_ZOOMS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// The first pointer move or zoom step that no frame shows yet.
static FIRST_INPUT: Mutex<Option<iced::time::Instant>> = Mutex::new(None);
static PREPARE_TIME_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static UPDATE_TIME_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LAST_FRAME_INSTANT: Mutex<Option<iced::time::Instant>> = Mutex::new(None);
static VIEW_FINISH_INSTANT: Mutex<Option<iced::time::Instant>> = Mutex::new(None);
#[cfg(not(target_arch = "wasm32"))]
static STDERR_TX: OnceLock<std::sync::mpsc::SyncSender<String>> = OnceLock::new();

fn lines() -> &'static Mutex<VecDeque<String>> {
    LINES.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_LINES)))
}

fn diagnostic_lines() -> &'static Mutex<VecDeque<String>> {
    DIAGNOSTIC_LINES.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_DIAGNOSTIC_LINES)))
}

fn note_input(now: iced::time::Instant) {
    FIRST_INPUT.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(now);
}

/// Record a pointer move event received in update.
pub fn note_pointer_move() {
    if enabled() {
        let now = iced::time::Instant::now();
        POINTER_MOVES.fetch_add(1, Ordering::Relaxed);
        note_input(now);
        *LAST_POINTER_MOVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
        let mut first = FIRST_POINTER_MOVE.lock().unwrap_or_else(|e| e.into_inner());
        if first.is_none() {
            *first = Some(now);
        }
    }
}

/// Whether pointer movement is waiting to be attributed to the next rendered frame.
pub fn has_pending_pointer_moves() -> bool {
    POINTER_MOVES.load(Ordering::Relaxed) > 0
}

/// Record a zoom event received in update.
pub fn note_scroll_zoom() {
    if enabled() {
        SCROLL_ZOOMS.fetch_add(1, Ordering::Relaxed);
        note_input(iced::time::Instant::now());
    }
}

/// Accumulate time spent handling an update message in this batch.
pub fn note_update_time(duration_us: u64) {
    if enabled() {
        UPDATE_TIME_US.fetch_add(duration_us, Ordering::Relaxed);
    }
}

/// Record the time a frame took to prepare its views.
pub fn note_prepare_time(prepare_ms: f64) {
    if enabled() {
        PREPARE_TIME_US.store((prepare_ms * 1000.0) as u64, Ordering::Relaxed);
    }
}

/// Mark when view() finishes, to time the layout/draw gap until prepare().
pub fn note_view_finish() {
    if enabled() {
        let mut guard = VIEW_FINISH_INSTANT
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *guard = Some(iced::time::Instant::now());
        drop(guard);
        *DRAW_SPANS.lock().unwrap_or_else(|e| e.into_inner()) = DrawSpans::default();
    }
}

/// When the drawing's own part of a frame's draw ran, and when what lies over
/// it was done.
#[derive(Clone, Copy, Default)]
struct DrawSpans {
    scene: Option<(iced::time::Instant, iced::time::Instant)>,
    overlay: Option<iced::time::Instant>,
}

static DRAW_SPANS: Mutex<DrawSpans> = Mutex::new(DrawSpans { scene: None, overlay: None });
static LAST_GAP: Mutex<String> = Mutex::new(String::new());

/// A drawing view was made ready to draw from `started` until now.
pub fn note_scene_drawn(started: iced::time::Instant) {
    if enabled() {
        let mut spans = DRAW_SPANS.lock().unwrap_or_else(|e| e.into_inner());
        let first = spans.scene.map_or(started, |(first, _)| first);
        spans.scene = Some((first, iced::time::Instant::now()));
    }
}

/// The markers over the drawing are drawn.
pub fn note_overlay_drawn() {
    if enabled() {
        let mut spans = DRAW_SPANS.lock().unwrap_or_else(|e| e.into_inner());
        spans.overlay = Some(iced::time::Instant::now());
    }
}

/// The gap between view() finish and prepare() start, and what it went into:
/// the layout and the panels drawn first, the drawing, the markers over it,
/// and the rest, in which the window system hands over the next picture.
pub fn take_view_to_prepare() -> Option<(f64, String)> {
    if !enabled() {
        return None;
    }
    let viewed = VIEW_FINISH_INSTANT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()?;
    let spans = std::mem::take(&mut *DRAW_SPANS.lock().unwrap_or_else(|e| e.into_inner()));
    let now = iced::time::Instant::now();
    let ms = |from: iced::time::Instant, to: iced::time::Instant| {
        to.saturating_duration_since(from).as_secs_f64() * 1000.0
    };
    let parts = spans.scene.map_or_else(String::new, |(start, end)| {
        let over = spans.overlay.filter(|over| *over > end).unwrap_or(end);
        format!(
            "layout={:.1} scene={:.1} overlay={:.1} rest={:.1}",
            ms(viewed, start),
            ms(start, end),
            ms(end, over),
            ms(over, now),
        )
    });
    LAST_GAP.lock().unwrap_or_else(|e| e.into_inner()).clone_from(&parts);
    Some((ms(viewed, now), parts))
}

/// Record a completed frame render and report frame-to-frame interval, batched moves, and update time.
pub fn note_frame_render(encode_ms: f64) {
    if !enabled() {
        return;
    }
    let moves = POINTER_MOVES.swap(0, Ordering::Relaxed);
    let input_to_render_ms = if moves > 0 {
        LAST_POINTER_MOVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .map(|last_move| last_move.elapsed().as_secs_f64() * 1000.0)
    } else {
        None
    };
    let oldest_input_to_render_ms = if moves > 0 {
        FIRST_POINTER_MOVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .map(|first_move| first_move.elapsed().as_secs_f64() * 1000.0)
    } else {
        None
    };
    let zooms = SCROLL_ZOOMS.swap(0, Ordering::Relaxed);
    let update_us = UPDATE_TIME_US.swap(0, Ordering::Relaxed);
    let prepare_ms = PREPARE_TIME_US.swap(0, Ordering::Relaxed) as f64 / 1000.0;
    let gap = std::mem::take(&mut *LAST_GAP.lock().unwrap_or_else(|e| e.into_inner()));
    let first_input = FIRST_INPUT.lock().unwrap_or_else(|e| e.into_inner()).take();
    let mut guard = LAST_FRAME_INSTANT.lock().unwrap_or_else(|e| e.into_inner());
    let now = iced::time::Instant::now();
    let prev = guard.replace(now);
    if let Some(prev) = prev {
        let interval_ms = (now - prev).as_secs_f64() * 1000.0;
        let update_ms = update_us as f64 / 1000.0;
        // Idle high-refresh rendering can produce hundreds of samples per second
        // and evict the pointer measurements before the user copies the trace.
        // Frame cadence is useful here only when it contains input activity.
        if moves > 0 || zooms > 0 {
            if let Some(waited) = first_input.map(|first| (now - first).as_secs_f64() * 1000.0) {
                // `interval` tells a slow frame from a late one: without a
                // pause it is what the screen waited for.
                let line = format!(
                    "[perf] frame-late input={waited:.2}ms interval={interval_ms:.2}ms moves={moves} zooms={zooms} update={update_ms:.2}ms prepare={prepare_ms:.2}ms encode={encode_ms:.2}ms {gap}"
                );
                keep_slowest(&LATE_FRAMES, waited, &line);
            }
            record(format_args!(
                "[perf] frame-interval {:>7.1}ms moves_batched={:<3} zooms={:<2} update_batch={:.2}ms encode={:.2}ms",
                interval_ms, moves, zooms, update_ms, encode_ms
            ));
        }
    }
    if let Some(latency_ms) = input_to_render_ms {
        if let Some(oldest_ms) = oldest_input_to_render_ms {
            record(format_args!(
                "[perf] input-to-render {:>6.2}ms moves_batched={moves} oldest_input={oldest_ms:.2}ms",
                latency_ms
            ));
        } else {
            record(format_args!(
                "[perf] input-to-render {:>6.2}ms moves_batched={moves}",
                latency_ms
            ));
        }
    }
}

/// True when tracing was requested with `PERF=1` or the in-app panel is open.
pub fn enabled() -> bool {
    UI_ENABLED.load(Ordering::Relaxed)
        || *ENV_ENABLED.get_or_init(|| std::env::var_os("PERF").is_some())
}

/// Elapsed diagnostic time; a disabled timer never reads the clock.
pub fn elapsed_ms(start: Option<iced::time::Instant>) -> f64 {
    start.map_or(0.0, |start| start.elapsed().as_secs_f64() * 1000.0)
}

/// Enable or disable collection driven by the in-app `PERF` command.
pub fn set_ui_enabled(enabled: bool) {
    UI_ENABLED.store(enabled, Ordering::Relaxed);
}

/// Write one performance line to stderr and retain it for the in-app panel.
pub fn record(args: fmt::Arguments<'_>) {
    if !enabled() {
        return;
    }
    keep(args.to_string(), &lines(), MAX_LINES);
}

/// Like [`record`], but the line also lands in the eviction-proof diagnostic
/// ring appended at the end of [`snapshot_text`].
pub fn record_diagnostic(args: fmt::Arguments<'_>) {
    if !enabled() {
        return;
    }
    let line = args.to_string();
    keep(line.clone(), &lines(), MAX_LINES);
    keep(line, &diagnostic_lines(), MAX_DIAGNOSTIC_LINES);
}

/// Record what a frame that took `encode_ms` drew. The slowest of them stay
/// in [`snapshot_text`] however long ago they were.
pub fn record_frame_draws(encode_ms: f64, args: fmt::Arguments<'_>) {
    if !enabled() {
        return;
    }
    let line = format!("[perf] frame-draws encode={encode_ms:.2}ms {args}");
    keep_slowest(&SLOW_FRAMES, encode_ms, &line);
    keep(line, &lines(), MAX_LINES);
}

/// Keeps `line` in `sink` if its time is among the longest there.
fn keep_slowest(sink: &Mutex<Vec<(f64, String)>>, ms: f64, line: &str) {
    let mut slow = sink.lock().unwrap_or_else(|e| e.into_inner());
    let at = slow.partition_point(|(kept, _)| *kept >= ms);
    if at < MAX_SLOW_FRAMES {
        slow.insert(at, (ms, line.to_string()));
        slow.truncate(MAX_SLOW_FRAMES);
    }
}

fn keep(line: String, sink: &Mutex<VecDeque<String>>, max: usize) {
    // Terminal writes can block the UI/render thread when its pipe is slow.
    // PERF is diagnostic and must not create the hitch it is measuring.
    #[cfg(not(target_arch = "wasm32"))]
    {
        let tx = STDERR_TX.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::sync_channel::<String>(1024);
            let _ = std::thread::Builder::new()
                .name("ocs-perf-log".to_string())
                .spawn(move || {
                    while let Ok(line) = rx.recv() {
                        eprintln!("{line}");
                    }
                });
            tx
        });
        let _ = tx.try_send(line.clone());
    }
    #[cfg(target_arch = "wasm32")]
    eprintln!("{line}");
    let mut entries = sink.lock().unwrap_or_else(|e| e.into_inner());
    if entries.len() == max {
        entries.pop_front();
    }
    entries.push_back(line);
}

/// Plain-text snapshot used by the panel and its Copy button.
pub fn snapshot_text() -> String {
    let entries = lines().lock().unwrap_or_else(|e| e.into_inner());
    let diagnostics = diagnostic_lines().lock().unwrap_or_else(|e| e.into_inner());
    let mut text = entries
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    if !diagnostics.is_empty() {
        text.push_str("\n-- diagnostic markers (eviction-proof) --\n");
        text.push_str(
            &diagnostics
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    for (title, sink) in [("slowest frames", &SLOW_FRAMES), ("longest waits after a pan or zoom", &LATE_FRAMES)] {
        let slow = sink.lock().unwrap_or_else(|e| e.into_inner());
        if !slow.is_empty() {
            text.push_str(&format!("\n-- {title} --"));
            for (_, line) in slow.iter() {
                text.push('\n');
                text.push_str(line);
            }
        }
    }
    text
}

/// A short tail for the live HUD. The full 500-line history remains available
/// to Copy, while rendering a large monolithic text widget on every mouse event
/// is avoided.
pub fn snapshot_tail_text(max_lines: usize) -> String {
    let entries = lines().lock().unwrap_or_else(|e| e.into_inner());
    let skip = entries.len().saturating_sub(max_lines);
    entries
        .iter()
        .skip(skip)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn clear() {
    lines().lock().unwrap_or_else(|e| e.into_inner()).clear();
    diagnostic_lines()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    SLOW_FRAMES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    LATE_FRAMES.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

#[macro_export]
macro_rules! perf_record {
    ($($arg:tt)*) => {
        $crate::perf::record(format_args!($($arg)*))
    };
}

#[macro_export]
macro_rules! perf_record_diagnostic {
    ($($arg:tt)*) => {
        $crate::perf::record_diagnostic(format_args!($($arg)*))
    };
}

/// Wall-clock breakdown of the file-open phases, in milliseconds.
#[derive(Debug, Clone, Copy, Default)]
pub struct OpenTimings {
    pub parse_ms: u32,
    pub purge_ms: u32,
    pub caches_ms: u32,
    pub xref_ms: u32,
    /// The FINALIZING phase: `prepare_open_geometry` — first full Model
    /// tessellation plus interaction index. Previously unmeasured, which made
    /// it indistinguishable from parse time in an open that appeared to stall.
    pub finalize_ms: u32,
}

#[cfg(test)]
mod slow_frame_tests {
    use super::*;

    /// The frames of a stutter are still in the copy after thousands of lines
    /// of the idle frames that follow it.
    #[test]
    fn the_slowest_frames_outlive_the_ring() {
        set_ui_enabled(true);
        for ms in 0..30 {
            record_frame_draws(1000.0 + f64::from(ms), format_args!("slow-frame-test={ms}"));
        }
        for _ in 0..2 * MAX_LINES {
            record(format_args!("[perf] slow-frame-test idle"));
        }
        let text = snapshot_text();
        assert!(text.contains("-- slowest frames --"));
        // A frame that shows a zoom step tells how long the step waited.
        note_frame_render(1.0);
        note_scroll_zoom();
        note_prepare_time(3.0);
        note_frame_render(2.0);
        let late = snapshot_text();
        assert!(late.contains("-- longest waits after a pan or zoom --"), "{late}");
        assert!(late.contains("zooms=1") && late.contains("prepare=3.00ms encode=2.00ms"), "{late}");
        set_ui_enabled(false);
        let kept: Vec<&str> = text.lines().filter(|line| line.contains("slow-frame-test=")).collect();
        assert_eq!(kept.len(), MAX_SLOW_FRAMES);
        assert!(kept[0].ends_with("=29") && kept[9].ends_with("=20"), "{kept:?}");
    }
}
