//! Updates the app the way a person would, from a pretend GitHub.

#[path = "common/github.rs"]
mod github;
#[path = "common/window.rs"]
mod window;

use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use eframe::egui::{Key, ViewportCommand, ViewportId, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use github::{GitHub, NEW, RUNNING, Sending, program_in};
use tempfile::TempDir;
use toolkit::app::ToolkitApp;
use toolkit::recent::RecentFiles;
use toolkit::theme;
use toolkit::update::Updates;
use window::{click, has_button, wait_until};

const CHECK: &str = "Check for updates";

type App = Harness<'static, ToolkitApp>;

fn open(github: &GitHub, dir: &TempDir) -> App {
    let updates = github.updates(dir.path());
    Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .build_eframe(|cc| ToolkitApp::new(&cc.egui_ctx, RecentFiles::default()).with_updates(updates))
}

/// Opens the app and looks for an update until `text` is on the screen.
fn check(github: &GitHub, dir: &TempDir, text: &str) -> App {
    let mut app = open(github, dir);
    click(&mut app, CHECK);
    wait_until(&mut app, |app| app.query_by_label_contains(text).is_some());
    app
}

fn is_closing(app: &App) -> bool {
    app.output().viewport_output[&ViewportId::ROOT].commands.contains(&ViewportCommand::Close)
}

fn assert_nothing_changed(folder: &Path) {
    assert_eq!(std::fs::read(program_in(folder)).unwrap(), RUNNING);
    assert_eq!(std::fs::read_dir(folder).unwrap().count(), 1, "nothing is left behind");
}

#[test]
fn a_newer_version_takes_the_place_of_the_app_which_then_restarts() {
    let dir = TempDir::new().unwrap();
    let github = GitHub::with_release("1.10.0");
    let mut app = check(&github, &dir, "Version 1.10.0 is available");
    assert!(app.query_by_label_contains("You have version 1.2.0.").is_some());
    assert_nothing_changed(dir.path());

    app.get_by_label("Update").click();
    for _ in 0..2000 {
        app.step();
        if is_closing(&app) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    assert!(is_closing(&app));
    assert_eq!(std::fs::read(program_in(dir.path())).unwrap(), NEW);
    assert_eq!(std::fs::read(dir.path().join("toolkit.old.exe")).unwrap(), RUNNING);
}

#[test]
fn nothing_goes_online_until_the_button_is_clicked() {
    let dir = TempDir::new().unwrap();
    let github = GitHub::with_release("9.0.0");
    let mut app = open(&github, &dir);

    click(&mut app, "Organize PDF");
    app.run_steps(20);

    assert_eq!(github.requests.load(Relaxed), 0);
    assert!(app.query_by_label("Version 1.2.0").is_some());
}

#[test]
fn says_when_there_is_nothing_newer() {
    for version in ["1.2.0", "1.1.9"] {
        let dir = TempDir::new().unwrap();
        let mut app = check(&GitHub::with_release(version), &dir, "You have the latest version");
        click(&mut app, "OK");
        assert!(app.query_by_label("You have the latest version").is_none());
    }
    let dir = TempDir::new().unwrap();
    check(&GitHub::start(Sending::Whole), &dir, "You have the latest version");
}

#[test]
fn an_update_can_wait() {
    let dir = TempDir::new().unwrap();
    let github = GitHub::with_release("2.0.0");
    let mut app = check(&github, &dir, "Version 2.0.0 is available");

    click(&mut app, "Not now");
    assert!(!has_button(&app, "Update"));
    click(&mut app, CHECK);
    wait_until(&mut app, |app| has_button(app, "Update"));
    app.key_press(Key::Escape);
    app.run_steps(4);

    assert!(!has_button(&app, "Update"));
    assert_nothing_changed(dir.path());
}

#[test]
fn a_download_that_is_not_what_was_published_is_thrown_away() {
    let dir = TempDir::new().unwrap();
    let github = GitHub::start(Sending::Whole);
    let other = format!("\"sha256:{}\"", "0".repeat(64));
    github.answer(200, &github.release("2.0.0", &github.address, &other));
    let mut app = check(&github, &dir, "Version 2.0.0 is available");

    click(&mut app, "Update");
    wait_until(&mut app, |app| app.query_by_label_contains("did not arrive intact").is_some());

    assert_nothing_changed(dir.path());
}

#[test]
fn a_download_that_stops_halfway_is_thrown_away() {
    let dir = TempDir::new().unwrap();
    let github = GitHub::start(Sending::Half);
    github.publish("2.0.0");
    let mut app = check(&github, &dir, "Version 2.0.0 is available");

    click(&mut app, "Update");
    wait_until(&mut app, |app| app.query_by_label("The app was not updated").is_some());

    assert_nothing_changed(dir.path());
}

#[test]
fn a_download_can_be_cancelled() {
    let dir = TempDir::new().unwrap();
    let github = GitHub::start(Sending::Endless);
    github.publish("2.0.0");
    let files = || std::fs::read_dir(dir.path()).unwrap().count();
    let mut app = check(&github, &dir, "Version 2.0.0 is available");

    click(&mut app, "Update");
    assert!(app.query_by_label("Updating…").is_some());
    wait_until(&mut app, |_| files() == 2);
    click(&mut app, "Cancel");
    wait_until(&mut app, |app| app.query_by_label("Updating…").is_none());

    assert!(app.query_by_label("The app was not updated").is_none(), "that was the intention");
    // The dialog doesn't wait for the other thread, which removes its file a moment later.
    wait_until(&mut app, |_| files() == 1);
    assert_nothing_changed(dir.path());
}

#[test]
fn a_stalled_download_can_be_cancelled_and_tried_again() {
    let dir = TempDir::new().unwrap();
    let github = GitHub::start(Sending::Stuck);
    github.publish("2.0.0");
    let mut app = check(&github, &dir, "Version 2.0.0 is available");

    click(&mut app, "Update");
    click(&mut app, "Cancel");
    assert!(app.query_by_label("Updating…").is_none(), "at once, although nothing arrives any more");
    click(&mut app, CHECK);
    wait_until(&mut app, |app| has_button(app, "Update"));
    click(&mut app, "Update");

    assert!(app.query_by_label("Updating…").is_some());
    assert_eq!(std::fs::read(program_in(dir.path())).unwrap(), RUNNING);
}

#[test]
fn the_restart_waits_until_a_file_is_finished() {
    let dir = TempDir::new().unwrap();
    let github = GitHub::with_release("2.0.0");
    let is_closing = |window: &Harness<'_, (Updates, bool)>| {
        window.output().viewport_output[&ViewportId::ROOT].commands.contains(&ViewportCommand::Close)
    };
    let mut window = Harness::builder().build_ui_state(
        |ui, (updates, is_busy): &mut (Updates, bool)| updates.show(ui.ctx(), *is_busy),
        (github.updates(dir.path()), true),
    );
    theme::install(&window.ctx);
    let wait_for = |window: &mut Harness<'_, (Updates, bool)>, label: &str| {
        for _ in 0..2000 {
            window.step();
            if window.query_by_label(label).is_some() {
                return window.run_steps(2);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{label} did not appear");
    };
    let ctx = window.ctx.clone();
    window.state_mut().0.clicked(&ctx);
    wait_for(&mut window, "Update");
    window.get_by_label("Update").click();
    wait_for(&mut window, "The update is ready");
    assert!(!is_closing(&window));

    window.get_by_label("Restart later").click();
    window.run_steps(2);
    window.state_mut().1 = false;
    window.step();
    assert!(!is_closing(&window), "the user wanted to go on");
    assert_eq!(window.state().0.button(), "Restart to update");

    window.state_mut().1 = true;
    window.state_mut().0.clicked(&ctx);
    window.step();
    assert!(!is_closing(&window));
    window.state_mut().1 = false;
    window.step();
    assert!(is_closing(&window));
}

#[test]
fn a_release_that_can_not_be_trusted_is_refused() {
    let github = GitHub::start(Sending::Whole);
    let good = format!("\"sha256:{}\"", "0".repeat(64));
    let answers = [
        github.release("2.0.0", "https://example.com", &good),
        github.release("2.0.0", &github.address, "null"),
        github.release("2.0.0", &github.address, "\"md5:00\""),
        github.release("two", &github.address, &good),
        r#"{"tag_name": "v2.0.0", "assets": []}"#.to_string(),
        "not JSON".to_string(),
    ];
    for answer in answers {
        let dir = TempDir::new().unwrap();
        github.answer(200, &answer);
        check(&github, &dir, "The newest release on GitHub can't be used");
        assert_nothing_changed(dir.path());
    }
}

#[test]
fn a_problem_is_explained_and_can_be_tried_again() {
    let dir = TempDir::new().unwrap();
    let github = GitHub::start(Sending::Whole);
    github.answer(503, "busy");
    let mut app = check(&github, &dir, "GitHub answered with error 503");

    github.publish("2.0.0");
    click(&mut app, "Try again");
    wait_until(&mut app, |app| has_button(app, "Update"));
}

#[test]
fn says_when_there_is_no_internet() {
    let dir = TempDir::new().unwrap();
    let mut github = GitHub::start(Sending::Whole);
    // Nobody listens there.
    github.address = "http://127.0.0.1:1".to_string();

    check(&github, &dir, "Check your internet connection");
}

#[test]
fn an_app_from_the_store_leaves_updates_to_windows() {
    let mut app = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .build_eframe(|cc| ToolkitApp::new(&cc.egui_ctx, RecentFiles::default()).with_updates(None));
    app.run_steps(4);

    assert!(!has_button(&app, CHECK));
    assert!(app.query_by_label(&format!("Version {}", env!("CARGO_PKG_VERSION"))).is_some());
}
