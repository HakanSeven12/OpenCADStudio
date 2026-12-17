use super::*;

use super::background_task;
use crate::app::{Message, OpenCADStudio};
use iced::futures::StreamExt;
use iced::Task;
use crate::ui::messages::BackgroundMsg;

/// Pull the single message a finished background task produces, the same
/// way the headless automation driver consumes task streams.
fn next_message(task: Task<Message>) -> Message {
    let mut stream =
        iced_runtime::task::into_stream(task).expect("background_task yields a stream");
    match iced::futures::executor::block_on(stream.next()) {
        Some(iced_runtime::Action::Output(message)) => message,
        other => panic!("expected task output, got {other:?}"),
    }
}

#[test]
fn worker_panic_becomes_a_failure_message() {
    let task = background_task(
        "STL export",
        || panic!("worker exploded"),
        |()| Message::Noop,
    );
    match next_message(task) {
        Message::Background(BackgroundMsg::BackgroundTaskFailed { context, detail }) => {
            assert_eq!(context, "STL export");
            assert!(
                detail.contains("worker exploded"),
                "detail should carry the panic message, got: {detail}"
            );
        }
        other => panic!("expected BackgroundTaskFailed, got {other:?}"),
    }
}

#[test]
fn worker_panic_is_reported_on_the_command_line() {
    let mut app = OpenCADStudio::new_for_test();
    let task = background_task(
        "STL export",
        || panic!("worker exploded"),
        |()| Message::Noop,
    );
    app.drive_headless_task(task)
        .expect("failed worker task drives headlessly");
    let error = app
        .command_line
        .last_error
        .as_deref()
        .expect("worker panic reported as an error");
    assert!(error.contains("STL export"), "error = {error}");
    assert!(error.contains("worker exploded"), "error = {error}");
}

/// What the status bar would list at `ahead` from now if this test's own,
/// uniquely named job ran alone. The registry is the process's: a job of a
/// test running beside this one that has been shown would list this one too
/// while it is still young.
fn listed(label: &str, ahead: std::time::Duration) -> bool {
    crate::app::background_jobs::global()
        .view_at_of(label, iced::time::Instant::now() + ahead)
        .is_some_and(|view| view.labels.iter().any(|l| l == label))
}

#[test]
fn a_running_job_is_listed_until_its_result_is_processed() {
    let label = "HEADLESS_JOB_LISTED";
    let (release, hold) = std::sync::mpsc::channel::<()>();
    let task = background_task(
        label,
        move || {
            let _ = hold.recv();
            7
        },
        |value: i32| {
            Message::Background(BackgroundMsg::BackgroundTaskFailed {
                context: "done".into(),
                detail: value.to_string(),
            })
        },
    );
    // Still running: registered, hidden while it is young, shown once it has
    // run past the threshold.
    assert!(!listed(label, std::time::Duration::ZERO));
    assert!(listed(label, crate::app::background_jobs::SHOW_AFTER));
    assert!(crate::app::background_jobs::global().any_running());

    release.send(()).unwrap();
    let mut app = OpenCADStudio::new_for_test();
    app.drive_headless_task(task)
        .expect("task drives headlessly");
    assert!(
        !listed(label, std::time::Duration::from_secs(60)),
        "the job is gone once its result is processed"
    );
}

#[test]
fn a_panicking_job_is_not_left_listed() {
    let label = "HEADLESS_JOB_PANIC";
    let task = background_task(label, || panic!("worker exploded"), |()| Message::Noop);
    assert!(listed(label, crate::app::background_jobs::SHOW_AFTER));
    let mut app = OpenCADStudio::new_for_test();
    app.drive_headless_task(task)
        .expect("task drives headlessly");
    assert!(!listed(label, std::time::Duration::from_secs(60)));
}

#[test]
fn a_dropped_task_does_not_leave_its_job_listed() {
    let label = "HEADLESS_JOB_DROPPED";
    let (release, hold) = std::sync::mpsc::channel::<()>();
    let task = background_task(
        label,
        move || {
            let _ = hold.recv();
        },
        |()| Message::Noop,
    );
    assert!(listed(label, crate::app::background_jobs::SHOW_AFTER));
    drop(task);
    assert!(!listed(label, std::time::Duration::from_secs(60)));
    let _ = release.send(());
}
