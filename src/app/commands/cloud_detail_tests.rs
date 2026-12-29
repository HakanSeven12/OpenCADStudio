//! A view close to a large point cloud draws the points that its file has
//! there. The flight is that of the attach tests, held as if it had too many
//! points to be read whole.

use super::las_attach_tests::{attach, flight, E, N};
use super::test_support::new_app;
use super::*;
use crate::scene::model::point_cloud::{
    detail, test_held_lock, test_hold_thinned, PointCloudSet, ViewFocus,
};
use crate::ui::messages::BackgroundMsg;

/// What the view on the whole flight draws once it rests.
fn drawn(app: &OpenCADStudio) -> Arc<PointCloudSet> {
    let scene = &app.tabs[app.active_tab].scene;
    while scene.navigating_lod() {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let focus = ViewFocus {
        view: 0,
        center: [E + 15.0, N + 15.0, 0.0],
        right: [1.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        half: [20.0, 20.0],
    };
    scene.point_clouds_for_viewport(
        scene.model_space_block_handle(),
        &Default::default(),
        false,
        0,
        &Default::default(),
        &Default::default(),
        Some(focus),
    )
}

fn come(app: &mut OpenCADStudio, path: &std::path::Path, failure: Option<&str>) {
    let done = point_cloud::ReadDone {
        path: path.to_path_buf(),
        failure: failure.map(str::to_string),
        detail: true,
    };
    let _ = app.update(Message::Background(BackgroundMsg::PointCloudRead(done)));
}

#[test]
fn a_close_view_draws_the_points_of_the_file_when_they_come() {
    let _held = test_held_lock();
    let mut app = new_app();
    let file = flight();
    let path = file.write("close-view.las");
    attach(&mut app, "-POINTCLOUDATTACH", &path);
    test_hold_thinned(&path, 4000).expect("a cloud");
    let step = file.points.len().div_ceil(4000);
    let count = |set: &PointCloudSet| {
        set.clouds
            .iter()
            .map(|cloud| cloud.instances.len())
            .sum::<usize>()
    };
    let first = drawn(&app);
    assert_eq!(
        count(&first),
        file.points.len().div_ceil(step),
        "those of the cloud"
    );
    detail::settle();
    let (epoch, saved) = {
        let scene = &app.tabs[app.active_tab].scene;
        (scene.epochs.geometry_epoch, scene.drawing_epoch())
    };
    come(&mut app, &path, None);
    let then = drawn(&app);
    assert_eq!(count(&then), file.points.len(), "all of the file");
    assert!(
        Arc::ptr_eq(&then, &drawn(&app)),
        "the same ones until the view moves"
    );
    let scene = &app.tabs[app.active_tab].scene;
    assert_eq!(
        (scene.epochs.geometry_epoch, scene.drawing_epoch()),
        (epoch, saved),
        "nothing in the drawing changed"
    );
    assert_eq!(app.command_line.last_error, None);
    point_cloud::release(&path);
    let _ = std::fs::remove_file(path);
}

/// What cannot be read is told, and the clouds of the drawings stay.
#[test]
fn points_that_cannot_be_read_are_told() {
    let _held = test_held_lock();
    let mut app = new_app();
    let path = flight().write("close-fails.las");
    test_hold_thinned(&path, 4000).expect("a cloud");
    come(
        &mut app,
        std::path::Path::new("far.las"),
        Some("the disk is gone"),
    );
    let said = app.command_line.last_error.as_deref();
    assert_eq!(
        said,
        Some("Point cloud far.las cannot be read: the disk is gone")
    );
    assert!(point_cloud::test_is_held(&path));
    point_cloud::release(&path);
    let _ = std::fs::remove_file(path);
}
