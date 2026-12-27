use super::*;
use crate::knowledge::session::Session;
use crate::tests::{TestEnvGuard, TestGitWorkspace, env_lock};
use std::os::unix::fs::symlink;
use std::sync::Arc;

fn checkout(repo: &TestGitWorkspace) -> Source {
    let root = repo.path().join("cockpit");
    let cache = repo.path().join("build cache");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(cache.join("fast/run")).unwrap();
    symlink(&cache, root.join("target")).unwrap();
    let run = cache.join("fast/run/angel-123-private");
    fs::write(&run, "old process image").unwrap();
    fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
    fs::write(root.join("src/ui.rs"), "already dirty").unwrap();
    fs::write(
        cache.join("fast/angel.d"),
        format!("angel: {}/src/ui.rs\n", root.display()),
    )
    .unwrap();
    Source::locate(&root, &run).unwrap()
}

fn app_for(repo: &TestGitWorkspace, source: Source) -> crate::App {
    let mut app = crate::seed_preview_app();
    app.tools = Arc::new(repo.registry());
    app.session = Session::with_id_for("reborn-test", repo.path());
    app.input.clear();
    app.reborn.target = Some(Target::Source(source));
    app
}

#[test]
fn reborn_launcher_uses_real_profile_output_not_private_run_link() {
    let repo = TestGitWorkspace::new("reborn-profile");
    let source = checkout(&repo);
    assert_eq!(source.profile, "fast");
    assert_eq!(
        source.output,
        repo.path()
            .canonicalize()
            .unwrap()
            .join("build cache/fast/angel")
    );
    let cmd = source.command();
    let args = cmd.get_args().collect::<Vec<_>>();
    assert!(
        args.windows(2)
            .any(|a| a[0] == "--profile" && a[1] == "fast")
    );
    assert!(Source::locate(&source.root, &source.root.join("src/main.rs")).is_none());
    for profile in ["debug", "release"] {
        let bin = source.root.join("target").join(profile).join("angel");
        fs::create_dir_all(bin.parent().unwrap()).unwrap();
        fs::write(&bin, "").unwrap();
        assert_eq!(Source::locate(&source.root, &bin).unwrap().profile, profile);
    }
}

#[test]
fn reborn_ordinary_edit_waits_for_approval_not_docs_unrelated_projects_or_dirty_start() {
    let _lock = env_lock();
    let _env = [
        TestEnvGuard::set("ANGEL_YOLO", "0"),
        TestEnvGuard::set("ANGEL_YOLO_SMART", "0"),
    ];
    let repo = TestGitWorkspace::new("reborn-ordinary");
    let source = checkout(&repo);
    let ui = source.root.join("src/ui.rs");
    let mut app = app_for(&repo, source);
    app.reborn_begin_turn();
    fs::write(repo.path().join("note.md"), "ordinary work").unwrap();
    app.reborn_after_turn();
    assert!(app.reborn.pending.is_none());
    app.reborn_begin_turn();
    fs::write(&ui, "changed during this turn").unwrap();
    app.reborn_after_turn();
    app.drain_reborn();
    assert!(app.pending_approval.is_some());
    assert!(app.reborn_rx.is_none());
    app.answer_approval(Decision::Deny);
    app.drain_reborn();
    assert!(app.reborn.pending.is_none() && !app.should_quit);
    let other = TestGitWorkspace::new("reborn-other");
    app.tools = Arc::new(other.registry());
    app.reborn_begin_turn();
    fs::write(ui, "elsewhere").unwrap();
    app.reborn_after_turn();
    assert!(app.reborn.pending.is_none());
}

#[test]
fn reborn_merge_builds_and_resumes_the_exact_session_after_draft_clears() {
    let _lock = env_lock();
    let repo = TestGitWorkspace::new("reborn-merge");
    let _sessions = TestEnvGuard::set(
        "ANGEL_SESSION_DIR",
        repo.path().join("sessions").to_str().unwrap(),
    );
    let source = checkout(&repo);
    let root = source.root.clone();
    let image = source.output.clone();
    fs::write(
        root.join("Cargo.toml"),
        r#"[package]
name = "angel"
version = "0.0.1"
edition = "2021"
[profile.fast]
inherits = "dev"
[features]
default = []
glass = []
scryglass-video = []
delve = []
"#,
    )
    .unwrap();
    fs::write(
        root.join("Cargo.lock"),
        "version = 4\n[[package]]\nname = \"angel\"\nversion = \"0.0.1\"\n",
    )
    .unwrap();
    fs::write(root.join("src/main.rs"), r#"fn main() { assert_eq!(std::env::args().nth(1).unwrap(), "--version"); println!("angelX-cockpit fixture"); }"#).unwrap();
    let mut app = app_for(&repo, source);
    app.history = vec![
        crate::ChatMsg::user("keep my task"),
        crate::ChatMsg::assistant("finished once"),
    ];
    app.reborn_after_merge(&root);
    app.drain_reborn();
    assert!(app.reborn_rx.is_some());
    assert!(app.pending_approval.is_none());
    app.input = "unsent draft".into();
    app.drain_reborn();
    assert!(!app.should_quit && app.input == "unsent draft");
    app.input.clear();
    for _ in 0..500 {
        app.drain_reborn();
        if app.reborn.pending.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(app.should_quit, "{}", app.messages.last().unwrap().text);
    assert_eq!(app.reborn_exec.as_ref(), Some(&image));
    let restart = Restart {
        exe: image,
        selectors: vec!["--driver".into(), "practice".into()],
        session: app.session.id.clone(),
        workspace: repo.path().to_owned(),
    };
    let command = restart.command();
    assert_eq!(command.get_current_dir(), Some(repo.path()));
    let args = command.get_args().map(|x| x.to_owned()).collect::<Vec<_>>();
    let launch = crate::interactive_launch::parse(&args).unwrap().unwrap();
    assert_eq!(launch.workspace.as_deref(), Some(repo.path()));
    assert_eq!(launch.driver.as_deref(), Some("practice"));
    assert!(launch.prompt.is_none() && launch.loop_start.is_none());
    let mut resumed = crate::seed_preview_app();
    resumed.tools = Arc::new(repo.registry());
    assert!(resumed.startup_resume(launch.resume.unwrap()));
    assert_eq!(resumed.session.id, app.session.id);
    assert_eq!(resumed.tools.session_id, app.session.id);
    assert_eq!(
        resumed.history.last().unwrap().content.as_ref(),
        "finished once"
    );
    assert!(resumed.reborn.pending.is_none());
}

#[test]
fn reborn_installed_update_must_stay_in_its_releases_directory() {
    let repo = TestGitWorkspace::new("reborn-upgrade");
    let releases = repo.path().canonicalize().unwrap().join("releases");
    let current = repo.path().join("current");
    let target = Target::Installed {
        releases: releases.clone(),
    };
    for root in [releases.join("v2"), repo.path().join("unrelated")] {
        let image = root.join("cockpit/target/release/angel");
        fs::create_dir_all(image.parent().unwrap()).unwrap();
        fs::write(root.join("PREBUILT.json"), "{}").unwrap();
        fs::write(&image, "not executable").unwrap();
        symlink(&root, &current).unwrap();
        if root.starts_with(&releases) {
            assert_eq!(target.image(), Some(image.clone()));
            assert!(target.prepare(image).is_err());
        } else {
            assert!(target.image().is_none());
        }
        fs::remove_file(&current).unwrap();
    }
}

#[test]
fn reborn_no_build_picks_up_only_a_new_image_and_defers_to_queued_work() {
    let _lock = env_lock();
    let repo = TestGitWorkspace::new("reborn-no-build");
    let mut source = checkout(&repo);
    source.build = false;
    let mut app = app_for(&repo, source.clone());
    app.reborn_begin_turn();
    fs::write(source.root.join("src/ui.rs"), "edit only, no build allowed").unwrap();
    app.reborn_after_turn();
    assert!(app.reborn.pending.is_none());
    app.reborn_shell_opened();
    fs::write(&source.output, "fresh build").unwrap();
    app.reborn_shell_exited();
    app.steer_queue.push(crate::ChatMsg::user("follow up"));
    app.drain_reborn();
    assert!(app.reborn.pending.is_some());
    assert!(app.reborn_rx.is_none());
    assert_eq!(app.steer_queue.len(), 1);
    app.exit_request = Some(crate::app::ExitRequest::WaitingForIdle);
    app.drain_reborn();
    assert!(app.reborn.pending.is_none());
    assert!(app.reborn_exec.is_none() && app.reborn_rx.is_none());
}

#[test]
fn reborn_stale_build_cannot_close_a_changed_session_or_apply_later_edits() {
    let _lock = env_lock();
    let repo = TestGitWorkspace::new("reborn-stale");
    let source = checkout(&repo);
    let mut app = app_for(&repo, source.clone());
    for switch in [false, true] {
        app.reborn_after_merge(&source.root);
        app.reborn.pending.as_mut().unwrap().phase = Phase::Building;
        let (tx, rx) = mpsc::channel();
        app.reborn_rx = Some(rx);
        tx.send(Ok(source.output.clone())).unwrap();
        if switch {
            app.session = Session::with_id_for("new-session", repo.path());
        } else {
            fs::write(source.root.join("src/ui.rs"), "new edits during build").unwrap();
        }
        app.drain_reborn();
        assert!(app.reborn.pending.is_none() && app.reborn_rx.is_none());
        assert!(!app.should_quit && app.reborn_exec.is_none());
    }
}
