//! Shared performance trace for terminal output and the in-app `PERF` panel.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

const MAX_LINES: usize = 2_000;
/// Diagnostic marker lines (gesture clears, drag tracking, press/release
/// bookends) survive ring eviction in their own small ring: an idle drawing
/// floods the main ring in under a minute, and a reproduction the user makes
/// minutes later must still be in the copy.
const MAX_DIAGNOSTIC_LINES: usize = 240;

/// The frames that took longest to draw, longest first: they are what a
/// report of a stutter needs, and the ring is overwritten within seconds.
const MAX_SLOW_FRAMES: usize = 10;

/// The lines kept for the panel and its Copy button.
struct Log {
    lines: VecDeque<String>,
    diagnostics: VecDeque<String>,
    slow_frames: Vec<(f64, String)>,
    /// The frames that a pan or zoom waited for longest: they show a step that
    /// is slow outside the drawing itself, which `slow_frames` can't.
    late_frames: Vec<(f64, String)>,
    /// The long steps logged since the frame before: a late frame names them.
    long_steps: Vec<String>,
}

/// A step this long (ms) is named under the late frame it was part of.
const LONG_STEP_MS: f64 = 5.0;
const MAX_LONG_STEPS: usize = 12;

static LOG: Mutex<Log> = Mutex::new(Log {
    lines: VecDeque::new(),
    diagnostics: VecDeque::new(),
    slow_frames: Vec::new(),
    late_frames: Vec::new(),
    long_steps: Vec::new(),
});

/// What is measured for the frame that comes next.
struct Frame {
    pointer_moves: usize,
    last_pointer_move: Option<iced::time::Instant>,
    first_pointer_move: Option<iced::time::Instant>,
    scroll_zooms: usize,
    /// The first pointer move or zoom step that no frame shows yet.
    first_input: Option<iced::time::Instant>,
    prepare_us: u64,
    update_us: u64,
    /// When the frame before was done.
    last_frame: Option<iced::time::Instant>,
    view_finish: Option<iced::time::Instant>,
    draw_spans: DrawSpans,
    last_gap: String,
}

static FRAME: Mutex<Frame> = Mutex::new(Frame {
    pointer_moves: 0,
    last_pointer_move: None,
    first_pointer_move: None,
    scroll_zooms: 0,
    first_input: None,
    prepare_us: 0,
    update_us: 0,
    last_frame: None,
    view_finish: None,
    draw_spans: DrawSpans { scene: None, overlay: None },
    last_gap: String::new(),
});

static UI_ENABLED: AtomicBool = AtomicBool::new(false);
static ENV_ENABLED: OnceLock<bool> = OnceLock::new();
#[cfg(not(target_arch = "wasm32"))]
static STDERR_TX: OnceLock<std::sync::mpsc::SyncSender<String>> = OnceLock::new();

fn log() -> MutexGuard<'static, Log> {
    LOG.lock().unwrap_or_else(|e| e.into_inner())
}

fn frame() -> MutexGuard<'static, Frame> {
    FRAME.lock().unwrap_or_else(|e| e.into_inner())
}

/// Record a pointer move event received in update.
pub fn note_pointer_move() {
    if enabled() {
        let now = iced::time::Instant::now();
        let mut frame = frame();
        frame.pointer_moves += 1;
        frame.first_input.get_or_insert(now);
        frame.last_pointer_move = Some(now);
        frame.first_pointer_move.get_or_insert(now);
    }
}

/// Whether pointer movement is waiting to be attributed to the next rendered frame.
pub fn has_pending_pointer_moves() -> bool {
    frame().pointer_moves > 0
}

/// Record a zoom event received in update.
pub fn note_scroll_zoom() {
    if enabled() {
        let mut frame = frame();
        frame.scroll_zooms += 1;
        frame.first_input.get_or_insert(iced::time::Instant::now());
    }
}

/// Accumulate time spent handling an update message in this batch.
pub fn note_update_time(duration_us: u64) {
    if enabled() {
        frame().update_us += duration_us;
    }
}

/// Record the time a frame took to prepare its views.
pub fn note_prepare_time(prepare_ms: f64) {
    if enabled() {
        frame().prepare_us = (prepare_ms * 1000.0) as u64;
    }
}

/// Mark when view() finishes, to time the layout/draw gap until prepare().
pub fn note_view_finish() {
    if enabled() {
        let mut frame = frame();
        frame.view_finish = Some(iced::time::Instant::now());
        frame.draw_spans = DrawSpans::default();
    }
}

/// When the drawing's own part of a frame's draw ran, and when what lies over
/// it was done.
#[derive(Clone, Copy, Default)]
struct DrawSpans {
    scene: Option<(iced::time::Instant, iced::time::Instant)>,
    overlay: Option<iced::time::Instant>,
}

/// A drawing view was made ready to draw from `started` until now.
pub fn note_scene_drawn(started: iced::time::Instant) {
    if enabled() {
        let spans = &mut frame().draw_spans;
        let first = spans.scene.map_or(started, |(first, _)| first);
        spans.scene = Some((first, iced::time::Instant::now()));
    }
}

/// The markers over the drawing are drawn.
pub fn note_overlay_drawn() {
    if enabled() {
        frame().draw_spans.overlay = Some(iced::time::Instant::now());
    }
}

/// The gap between view() finish and prepare() start, and what it went into:
/// the layout and the panels drawn first, the drawing, the markers over it,
/// and the rest, in which the window system hands over the next picture.
pub fn take_view_to_prepare() -> Option<(f64, String)> {
    if !enabled() {
        return None;
    }
    let mut frame = frame();
    let viewed = frame.view_finish.take()?;
    let spans = std::mem::take(&mut frame.draw_spans);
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
    frame.last_gap.clone_from(&parts);
    Some((ms(viewed, now), parts))
}

/// Record a completed frame render and report frame-to-frame interval, batched moves, and update time.
pub fn note_frame_render(encode_ms: f64) {
    if !enabled() {
        return;
    }
    let mut frame = frame();
    let moves = std::mem::take(&mut frame.pointer_moves);
    let (input_to_render_ms, oldest_input_to_render_ms) = if moves > 0 {
        let waited = |since: iced::time::Instant| since.elapsed().as_secs_f64() * 1000.0;
        (
            frame.last_pointer_move.take().map(waited),
            frame.first_pointer_move.take().map(waited),
        )
    } else {
        (None, None)
    };
    let zooms = std::mem::take(&mut frame.scroll_zooms);
    let update_us = std::mem::take(&mut frame.update_us);
    let prepare_ms = std::mem::take(&mut frame.prepare_us) as f64 / 1000.0;
    let gap = std::mem::take(&mut frame.last_gap);
    let first_input = frame.first_input.take();
    let now = iced::time::Instant::now();
    let prev = frame.last_frame.replace(now);
    drop(frame);
    let steps = std::mem::take(&mut log().long_steps);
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
                let mut line = format!(
                    "[perf] frame-late input={waited:.2}ms interval={interval_ms:.2}ms moves={moves} zooms={zooms} update={update_ms:.2}ms prepare={prepare_ms:.2}ms encode={encode_ms:.2}ms {gap}"
                );
                for step in &steps {
                    line.push_str("\n    ");
                    line.push_str(step);
                }
                keep_slowest(&mut log().late_frames, waited, line);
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
    let line = args.to_string();
    echo(&line);
    let mut log = log();
    note_long_step(&mut log.long_steps, &line);
    keep(line, &mut log.lines, MAX_LINES);
}

/// Adds `line` to the long steps of the coming frame when a time in it is
/// long. Stages of one step that count on from each other are named once.
fn note_long_step(steps: &mut Vec<String>, line: &str) {
    let step = line.trim_start_matches("[perf] ");
    let name = |step: &str| step.split_whitespace().next().map(str::to_string);
    let times = step.match_indices("ms").filter_map(|(at, _)| {
        let number = step[..at].rsplit(|c: char| !c.is_ascii_digit() && c != '.').next()?;
        number.parse::<f64>().ok()
    });
    let whole_frame = ["view-to-prepare", "frame-prepare", "frame-interval", "input-to-render"];
    if steps.len() < MAX_LONG_STEPS
        && !whole_frame.iter().any(|whole| step.starts_with(whole))
        && times.fold(0.0, f64::max) >= LONG_STEP_MS
        && steps.last().is_none_or(|last| name(last) != name(step))
    {
        steps.push(step.to_string());
    }
}

/// Like [`record`], but the line also lands in the eviction-proof diagnostic
/// ring appended at the end of [`snapshot_text`].
pub fn record_diagnostic(args: fmt::Arguments<'_>) {
    if !enabled() {
        return;
    }
    let line = args.to_string();
    // One line on stderr for each ring it is kept in.
    echo(&line);
    echo(&line);
    let mut log = log();
    keep(line.clone(), &mut log.lines, MAX_LINES);
    keep(line, &mut log.diagnostics, MAX_DIAGNOSTIC_LINES);
}

/// Record what a frame that took `encode_ms` drew. The slowest of them stay
/// in [`snapshot_text`] however long ago they were.
pub fn record_frame_draws(encode_ms: f64, args: fmt::Arguments<'_>) {
    if !enabled() {
        return;
    }
    let line = format!("[perf] frame-draws encode={encode_ms:.2}ms {args}");
    echo(&line);
    let mut log = log();
    keep_slowest(&mut log.slow_frames, encode_ms, line.clone());
    keep(line, &mut log.lines, MAX_LINES);
}

/// Keeps `line` in `slow` if its time is among the longest there.
fn keep_slowest(slow: &mut Vec<(f64, String)>, ms: f64, line: String) {
    let at = slow.partition_point(|(kept, _)| *kept >= ms);
    if at < MAX_SLOW_FRAMES {
        slow.insert(at, (ms, line));
        slow.truncate(MAX_SLOW_FRAMES);
    }
}

/// Write one line to stderr.
fn echo(line: &str) {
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
        let _ = tx.try_send(line.to_string());
    }
    #[cfg(target_arch = "wasm32")]
    eprintln!("{line}");
}

/// Keeps `line` at the end of `entries`, which hold `max` lines at most.
fn keep(line: String, entries: &mut VecDeque<String>, max: usize) {
    if entries.len() == max {
        entries.pop_front();
    }
    entries.push_back(line);
}

/// Plain-text snapshot used by the panel and its Copy button.
pub fn snapshot_text() -> String {
    let log = log();
    let mut text = log
        .lines
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    if !log.diagnostics.is_empty() {
        text.push_str("\n-- diagnostic markers (eviction-proof) --\n");
        text.push_str(
            &log.diagnostics
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    for (title, slow) in [("slowest frames", &log.slow_frames), ("longest waits after a pan or zoom", &log.late_frames)] {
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
    let entries = &log().lines;
    let skip = entries.len().saturating_sub(max_lines);
    entries
        .iter()
        .skip(skip)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn clear() {
    let mut log = log();
    log.lines.clear();
    log.diagnostics.clear();
    log.slow_frames.clear();
    log.late_frames.clear();
    log.long_steps.clear();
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

    /// A late frame names what took long in it, each step once.
    #[test]
    fn long_steps_are_picked_from_the_log_lines() {
        let mut steps = Vec::new();
        for line in [
            "[perf] view-to-prepare    93.9ms layout=6.0 scene=87.1",
            "[perf] hatch-lod     0.4ms instances=900",
            "[perf] vp-build hatches=61.5ms",
            "[perf] vp-build text=62.0ms",
            "[perf] text-build chars=70 total=12.5ms",
        ] {
            note_long_step(&mut steps, line);
        }
        assert_eq!(steps, ["vp-build hatches=61.5ms", "text-build chars=70 total=12.5ms"]);
    }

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
