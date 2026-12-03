// SPDX-License-Identifier: GPL-3.0-or-later
//! Click-through tests: the real app, driven by clicking its buttons (through
//! the accessibility tree, as a screen reader would). GitHub is the local
//! stand-in, so nothing ever reaches the real GitHub.
use super::*;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;

/// The light/dark choice is one setting for the whole program, so the window
/// tests take turns instead of running at the same time.
static ONE_WINDOW_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_window() -> std::sync::MutexGuard<'static, ()> {
    ONE_WINDOW_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn wait_until(h: &mut Harness<'_, App>, what: &str, f: impl Fn(&App) -> bool) {
    for _ in 0..1500 {
        h.step();
        if f(h.state()) {
            h.step();
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("timed out waiting for {what}");
}

fn steps(h: &mut Harness<'_, App>, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

/// Click the button whose name contains `text`.
fn click_button(h: &mut Harness<'_, App>, text: &str) {
    let n = h
        .query_all_by_label_contains(text)
        .find(|n| {
            n.accesskit_node().role() == egui::accesskit::Role::Button
                || n.accesskit_node().role() == egui::accesskit::Role::CheckBox
        })
        .unwrap_or_else(|| {
            let st = h.state();
            panic!(
                "no button named like \"{text}\" (ready {:?}, confirm {}, typing {}, palette {}, tour {:?})",
                st.ready,
                st.session.confirm,
                h.ctx.egui_wants_keyboard_input(),
                st.palette.is_some(),
                st.tour_step
            )
        });
    n.click_accesskit();
    steps(h, 2);
}

fn click_nav(h: &mut Harness<'_, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click_accesskit();
    steps(h, 3);
}

#[test]
fn click_through_the_app() {
    let _window = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = AppPaths::under(&d.path().join("app"));
    paths.ensure().unwrap();
    let mut cfg = Config::load(&paths);
    cfg.workspace_dir = d.path().join("ws").display().to_string();
    cfg.check_for_updates = false;
    cfg.theme = "dark".into();
    cfg.tour_seen = true;
    cfg.fallback_git_name = "StowLock Test".into();
    cfg.fallback_git_email = "test@example.invalid".into();
    cfg.save(&paths).unwrap();
    let zip = crate::fixtures::Sandbox::new(&d.path().join("sb"))
        .unwrap()
        .zip(
            "demo-app-v0.2.0.zip",
            &[("main.py", b"print('hi')\n", 0o644)],
        );

    let p2 = paths.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 860.0))
        .build_eframe(move |cc| App::new(cc, p2, Logger::new(None), None, None));
    // Let the start-up checks finish, then sign in to the stand-in GitHub.
    wait_until(&mut h, "start-up checks", |a| a.env.checked);
    {
        let a = h.state_mut();
        a.env.git = true;
        a.env.gh = true;
        a.env.login = Some("selftest-user".into());
        a.gh = Arc::new(crate::github::FakeGh::new(&d.path().join("gh")));
        a.build_poll = (0, 1);
    }
    steps(&mut h, 2);

    // Every screen opens from the sidebar.
    for (nav, marker) in [
        ("Projects", "projects in"),
        ("History", "Nothing pushed yet"),
        ("Health", "Run self-test"),
        ("Settings", "Update channel"),
    ] {
        click_nav(&mut h, nav);
        assert!(
            h.query_by_label_contains(marker).is_some(),
            "{nav} screen didn't show \"{marker}\""
        );
    }
    // Bug reports are in Settings › Help now.
    click_button(&mut h, "Write a bug report");
    assert!(h.query_by_label_contains("Also hide these words").is_some());
    click_nav(&mut h, "Settings");

    // Settings: the update channel and the theme switch.
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Stable")
        .click_accesskit();
    steps(&mut h, 2);
    assert_eq!(h.state().config.update_channel, "stable");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Light")
        .click_accesskit();
    steps(&mut h, 3);
    assert!(ui::is_light(), "Light theme didn't apply");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Dark")
        .click_accesskit();
    steps(&mut h, 3);
    assert!(!ui::is_light());

    // Stage & check a zip.
    click_nav(&mut h, "Stage");
    // A newer Rust is out: the Stage screen says so; Later hides it.
    h.state_mut().rust = Some(crate::rustcheck::RustState::UpdateAvailable {
        have: "1.100.0".into(),
        newest: "1.101.0".into(),
    });
    steps(&mut h, 2);
    assert!(h
        .query_by_label_contains("Rust 1.101.0 is available (you have 1.100.0)")
        .is_some());
    click_button(&mut h, "Later");
    steps(&mut h, 2);
    assert!(h
        .query_by_label_contains("Rust 1.101.0 is available")
        .is_none());
    // A browser's second copy of the same download, saved later: StowLock
    // offers it, so an older copy isn't checked by mistake.
    let copy = zip.with_file_name("demo-app-v0.2.0(1).zip");
    std::fs::copy(&zip, &copy).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    std::fs::File::options()
        .write(true)
        .open(&copy)
        .unwrap()
        .set_modified(later)
        .unwrap();
    h.state_mut().load_zip(zip.clone());
    steps(&mut h, 3);
    assert!(h.query_by_label_contains("saved today").is_some());
    click_button(&mut h, "Use the newer copy");
    assert_eq!(h.state().session.zip.as_deref(), Some(copy.as_path()));
    std::fs::remove_file(&copy).unwrap();
    h.state_mut().load_zip(zip.clone());
    steps(&mut h, 3);
    // The version comes from the zip: no typing.
    assert_eq!(h.state().session.tag, "v0.2.0");
    assert_eq!(h.state().session.channel, Channel::Stable);
    h.state_mut().session.private = false; // a new public repo
    click_button(&mut h, "Stage & check");
    wait_until(&mut h, "checks", |a| {
        a.session.checks.is_some() && a.busy.is_none()
    });
    steps(&mut h, 2);

    // The project on screen: a "Ready to push" card at the top of Stage
    // with the push button, and no pop-up as well (docs/notices.md).
    assert!(
        h.get_all_by_label_contains("Ready to push").count() > 0,
        "no Ready to push card"
    );
    assert!(h.query_by_label_contains("Push v0.2.0 to GitHub").is_some());
    assert!(h.state().ready.is_empty(), "a pop-up as well as the card");
    // Finished sections fold to one line each.
    assert!(h.query_by_label_contains("Checks, folded").is_some());
    assert!(h.query_by_label_contains("Unpacked, folded").is_some());
    click_button(&mut h, "Checks, folded");
    assert!(h.query_by_label_contains("Checks, open").is_some());
    click_button(&mut h, "Checks, open");
    // A passing check that can't be pushed (here, a version that isn't
    // valid) isn't "ready": no pop-up, and the review page can't push.
    {
        let c = (*h.state().session.checks.clone().unwrap()).clone();
        let a = h.state_mut();
        a.session.tag = "not a version".into();
        a.ready.clear();
        a.session.review_when_ready = true;
        a.handle(Msg::Checked(c));
        assert!(a.ready.is_empty(), "a blocked project got the ready pop-up");
        assert!(!a.push_blockers_now().is_empty());
        a.session.confirm = true; // the review page, opened another way
                                  // Nothing else holding the button back.
        a.session.public_ack = true;
        a.session.older_ack = true;
    }
    steps(&mut h, 3);
    let push = h
        .query_all_by_label_contains("Push not a version")
        .next()
        .expect("the review page's push button");
    assert!(
        egui_kittest::kittest::NodeT::accesskit_node(&push).is_disabled(),
        "the review page could push past a blocker"
    );
    // The review page says why (and the list's row too).
    assert!(h.query_all_by_label_contains("Blocked:").count() > 0);
    {
        let a = h.state_mut();
        a.session.confirm = false;
        a.session.tag = "v0.2.0".into();
        a.session.review_when_ready = false;
        a.session.public_ack = false;
        a.session.older_ack = false;
    }
    steps(&mut h, 2);
    // The checks' result arrives a moment before the job ends. A frame
    // drawn in between must not lose the Ready card.
    {
        let c = (*h.state().session.checks.clone().unwrap()).clone();
        let a = h.state_mut();
        a.ready.clear();
        a.busy = Some("Checking demo-app".into());
        a.session.review_when_ready = true;
        a.handle(Msg::Checked(c));
    }
    steps(&mut h, 3);
    h.state_mut().handle(Msg::Done);
    steps(&mut h, 2);
    click_button(&mut h, "Review files first");
    assert!(h.state().session.confirm, "the review page didn't open");
    assert!(
        h.query_by_label_contains("Everyone using an older version")
            .is_some(),
        "Who gets this"
    );
    assert!(h
        .query_by_label_contains("I understand this will be public")
        .is_some());
    click_button(&mut h, "to demo-app");
    steps(&mut h, 2);
    assert!(
        h.state().session.outcome.is_none(),
        "pushed on a double-click"
    );
    // Armed after half a second, but a public repo still needs the tick.
    std::thread::sleep(std::time::Duration::from_millis(600));
    steps(&mut h, 2);
    click_button(&mut h, "to demo-app");
    steps(&mut h, 2);
    assert!(
        h.state().session.outcome.is_none(),
        "pushed a public repo without the tick"
    );
    click_button(&mut h, "I understand this will be public");
    steps(&mut h, 2);
    // GitHub's build will fail, to check the build card.
    std::fs::create_dir_all(d.path().join("gh")).unwrap();
    // First GitHub builds: a countdown from the project's past builds.
    std::fs::write(d.path().join("gh/build.json"), r#"{"state":"running"}"#).unwrap();
    let started = chrono::Local::now().timestamp() - 120;
    std::fs::write(
        d.path().join("gh/progress.json"),
        format!(
            r#"{{"started":{started},"typical":600,"jobs":{{"jobs":[{{"name":"arch","status":"in_progress","conclusion":"","steps":[{{"name":"Set up","status":"completed"}},{{"name":"cargo test","status":"in_progress"}}]}}]}}}}"#
        ),
    )
    .unwrap();
    click_button(&mut h, "to demo-app");
    wait_until(&mut h, "push", |a| {
        a.session.outcome.is_some() && a.busy.is_none()
    });
    wait_until(&mut h, "the countdown", |a| {
        a.build.as_ref().is_some_and(|b| b.progress.is_some())
    });
    steps(&mut h, 2);
    assert!(h
        .query_by_label_contains("Step 2 of 2 · cargo test")
        .is_some());
    let left = h
        .state()
        .build_countdown()
        .expect("a countdown in the sidebar");
    assert!(left.starts_with('7') || left.starts_with('8'), "{left}");
    // Then it fails.
    std::fs::write(
        d.path().join("gh/build.json"),
        r#"{"state":"failed","step":"arch (cargo test --locked)","log":"test x ... FAILED"}"#,
    )
    .unwrap();

    // Finished state: no "already exists" warning, the next steps instead.
    assert!(h.query_by_label_contains("View on GitHub").is_some());
    assert!(h.query_by_label_contains("Add another zip").is_some());
    assert!(h.query_by_label_contains("already exists").is_none());
    assert!(
        d.path().join("gh").exists(),
        "nothing reached the stand-in GitHub"
    );

    // GitHub's build fails: say where, and offer to delete the release.
    wait_until(&mut h, "GitHub build", |a| {
        matches!(
            a.build.as_ref().and_then(|b| b.status.clone()),
            Some(crate::github::Build::Failed { .. })
        )
    });
    steps(&mut h, 2);
    assert!(h
        .query_by_label_contains("GitHub's build failed at arch (cargo test --locked)")
        .is_some());
    assert!(h
        .query_by_label_contains("It passed here but failed on GitHub")
        .is_some());

    // Re-run on GitHub: the re-run fails again, this time with a network
    // error, so StowLock says it's GitHub's problem, not the project's.
    std::fs::write(
        d.path().join("gh/rerun.json"),
        r#"{"state":"failed","step":"Install tools","log":"curl: (6) Could not resolve host: static.rust-lang.org"}"#,
    )
    .unwrap();
    click_button(&mut h, "Re-run on GitHub");
    wait_until(&mut h, "re-run watched", |a| {
        matches!(
            a.build.as_ref().and_then(|b| b.status.clone()),
            Some(crate::github::Build::Failed { ref step, .. }) if step == "Install tools"
        )
    });
    steps(&mut h, 2);
    assert!(h
        .query_by_label_contains("passing problem on GitHub's side")
        .is_some());
    click_button(&mut h, "Delete release and tag");
    click_button(&mut h, "Delete v0.2.0 from GitHub");
    wait_until(&mut h, "release removed", |a| {
        a.busy.is_none() && a.session.outcome.as_ref().is_some_and(|o| o.tag.is_none())
    });
    let fake = crate::github::FakeGh::new(&d.path().join("gh"));
    assert!(
        fake.releases("selftest-user", "demo-app").is_empty(),
        "release still on GitHub"
    );

    // The push shows in History.
    click_nav(&mut h, "History");
    assert!(
        // (The sidebar's list shows it too.)
        h.get_all_by_label_contains("demo-app").count() >= 2,
        "History is empty"
    );

    // The repo is deleted on GitHub: Projects flags the folder.
    std::fs::remove_dir_all(fake.bare("selftest-user", "demo-app")).unwrap();
    click_nav(&mut h, "Projects");
    click_button(&mut h, "Refresh");
    wait_until(&mut h, "repo list reloaded", |a| {
        a.repos_loading.is_empty()
            && a.github_repos("selftest-user")
                .is_some_and(|n| n.is_empty())
    });
    steps(&mut h, 2);
    assert!(
        h.query_by_label_contains("Not on GitHub anymore").is_some(),
        "deleted repo not flagged"
    );
    click_button(&mut h, "Remove the folder");
    assert!(h
        .query_by_label_contains("Move demo-app to the Trash")
        .is_some());
    click_button(&mut h, "Cancel");

    // Push it again: not an update any more, and the repo comes back.
    click_button(&mut h, "Push it again as a new repo");
    wait_until(&mut h, "re-check", |a| {
        a.session.checks.is_some() && a.busy.is_none()
    });
    assert_eq!(h.state().session.mode, Mode::New);
    assert!(h.state().session.deleted_on_github);
    steps(&mut h, 2);
    // This time, push straight from the Ready card: the pop-up shows it
    // going through (and asks first, for a new public repo).
    assert!(h.state().ready.is_empty(), "a pop-up as well as the card");
    // (No version this time, so the button says just that.)
    click_button(&mut h, "Push to GitHub");
    steps(&mut h, 2);
    assert!(h.state().batch.in_popup, "the pop-up has its rows");
    if h.query_by_label_contains("Push it as a public repo: demo-app")
        .is_some()
    {
        click_button(&mut h, "Push it as a public repo: demo-app");
    }
    // Nothing needed a tick, so it's already going through; otherwise the
    // pop-up's button waits half a second after it opens.
    if !h.state().batch.running {
        std::thread::sleep(std::time::Duration::from_millis(600));
        steps(&mut h, 2);
        click_button(&mut h, "Push to GitHub");
    }
    wait_until(&mut h, "push again", |a| {
        a.session.outcome.is_some() && a.busy.is_none() && a.batch.finished_at.is_some()
    });
    steps(&mut h, 2);
    // It says how it went, and that it's about to close, then closes.
    assert!(h
        .query_by_label_contains("This window will close in")
        .is_some());
    h.state_mut().batch.finished_at = Some(Instant::now() - Duration::from_secs(6));
    steps(&mut h, 3);
    assert!(h.state().batch.rows.is_empty(), "the pop-up closed itself");
    assert!(h
        .query_by_label_contains("This window will close in")
        .is_none());
    // Finished (pushed, nothing left to follow): it says it's leaving the
    // list, can be kept, and otherwise leaves after a minute.
    {
        let a = h.state_mut();
        a.build = None;
        a.session.outcome.as_mut().unwrap().nothing_to_push = false;
    }
    steps(&mut h, 3);
    let me = h.state().slot_id;
    if h.state().leaves_in(me).is_some() {
        assert!(h.query_by_label_contains("Leaving the list in").is_some());
        click_button(&mut h, "Keep it here");
        steps(&mut h, 2);
        assert!(h.state().leaves_in(me).is_none(), "Keep it here keeps it");
        h.state_mut().keep_done.clear();
        h.state_mut()
            .seen_done
            .insert(me, Instant::now() - Duration::from_secs(61));
        steps(&mut h, 3);
        assert!(
            h.state().slot_views().iter().all(|v| v.id != me),
            "a finished project left the list after a minute"
        );
        assert!(h.query_by_label_contains("It's in History").is_some());
    } else {
        panic!("not finished: {:?}", h.state().slot_views());
    }
    assert!(
        fake.bare("selftest-user", "demo-app").exists(),
        "repo not created again"
    );
    wait_until(&mut h, "repo list after push", |a| {
        a.github_repos("selftest-user")
            .is_some_and(|n| n.iter().any(|x| x == "demo-app"))
    });
}

/// A new install: the tour starts by itself and is remembered once done;
/// Ctrl+K finds commands, F1 lists the shortcuts, Esc closes, and the Help
/// menu offers the tour again.
#[test]
fn help_shortcuts_palette_and_tour() {
    let _window = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = AppPaths::under(&d.path().join("app"));
    paths.ensure().unwrap();
    let cfg = Config {
        workspace_dir: d.path().join("ws").display().to_string(),
        check_for_updates: false,
        rust_update_check: false,
        theme: "dark".into(),
        ..Config::default()
    };
    cfg.save(&paths).unwrap();
    let p2 = paths.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 860.0))
        .build_eframe(move |cc| App::new(cc, p2, Logger::new(None), None, None));
    // Let the start-up checks finish first (they may switch to Settings).
    wait_until(&mut h, "start-up checks", |a| a.env.checked);
    steps(&mut h, 3);
    assert_eq!(
        h.state().tour_step,
        Some(0),
        "the tour starts on a new install"
    );
    assert!(h.query_by_label_contains("Welcome to StowLock").is_some());
    for _ in 1..help::TOUR.len() - 1 {
        click_button(&mut h, "Next");
    }
    assert_eq!(h.state().tab, Tab::Settings, "the tour shows each part");
    click_button(&mut h, "Next");
    click_button(&mut h, "Done");
    assert_eq!(h.state().tour_step, None);
    assert!(Config::load(&paths).tour_seen, "the tour is remembered");

    // Ctrl+K, type, Enter.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    steps(&mut h, 2);
    assert!(h.state().palette.is_some(), "Ctrl+K opens the palette");
    h.event(egui::Event::Text("health".into()));
    steps(&mut h, 2);
    h.key_press(egui::Key::Enter);
    steps(&mut h, 3);
    assert!(h.state().palette.is_none());
    assert_eq!(h.state().tab, Tab::Health, "Enter ran the command");

    // Ctrl+1 and Ctrl+, go to tabs.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num1);
    steps(&mut h, 2);
    assert_eq!(h.state().tab, Tab::Stage);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Comma);
    steps(&mut h, 2);
    assert_eq!(h.state().tab, Tab::Settings);

    // F1 lists the shortcuts; Esc closes it.
    h.key_press(egui::Key::F1);
    steps(&mut h, 2);
    assert!(h.query_by_label_contains("Find any command").is_some());
    h.key_press(egui::Key::Escape);
    steps(&mut h, 2);
    assert!(!h.state().show_shortcuts);

    // The Help menu offers the tour again.
    click_nav(&mut h, "Settings");
    click_button(&mut h, "Take the tour");
    assert_eq!(h.state().tour_step, Some(0));
    h.key_press(egui::Key::Escape);
    steps(&mut h, 2);
    assert_eq!(h.state().tour_step, None);
}

/// Every control on every screen has a name a screen reader can say (and the
/// tests can find). Checked on each screen, not only the one that happens to
/// be showing when the window opens.
#[test]
fn every_screen_names_its_controls() {
    let _window = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = AppPaths::under(&d.path().join("app"));
    paths.ensure().unwrap();
    let cfg = Config {
        workspace_dir: d.path().join("ws").display().to_string(),
        check_for_updates: false,
        rust_update_check: false,
        tour_seen: true,
        // The theme is one setting for the whole test run: keep every test dark.
        theme: "dark".into(),
        ..Config::default()
    };
    cfg.save(&paths).unwrap();
    let p2 = paths.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 2400.0))
        .build_eframe(move |cc| App::new(cc, p2, Logger::new(None), None, None));
    wait_until(&mut h, "start-up checks", |a| a.env.checked);
    for tab in [
        Tab::Stage,
        Tab::Projects,
        Tab::History,
        Tab::Health,
        Tab::Report,
        Tab::Settings,
    ] {
        h.state_mut().tab = tab;
        steps(&mut h, 3);
        let unnamed = h.unnamed_widgets();
        assert!(unnamed.is_empty(), "{tab:?}: {unnamed:#?}");
    }
    // The palette and the tour too.
    h.state_mut().palette = Some(help::Palette::default());
    h.state_mut().tour_step = Some(0);
    steps(&mut h, 3);
    assert!(h.unnamed_widgets().is_empty(), "{:#?}", h.unnamed_widgets());
}

#[test]
fn hints_and_hidden_counts_read_right() {
    // A sentence isn't shown as a command to paste.
    assert!(super::stage::is_command(
        "sudo pacman -S --needed ttf-dejavu"
    ));
    assert!(super::stage::is_command("pip install pytest"));
    assert!(!super::stage::is_command(
        "This looks like a font difference: the text is wider with GitHub's fonts."
    ));
    // Every hidden thing is counted, home-folder paths included.
    let report = "user <user> on <host>\nrepo <repo-1> by <account-1>\nfolder ~/Projects/x\nkey <secret> at <ip>\n";
    assert_eq!(count_hidden(report), 7);
}

#[test]
fn several_projects_at_once() {
    let _window = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = AppPaths::under(&d.path().join("app"));
    paths.ensure().unwrap();
    let mut cfg = Config::load(&paths);
    cfg.workspace_dir = d.path().join("ws").display().to_string();
    cfg.check_for_updates = false;
    cfg.theme = "dark".into();
    cfg.tour_seen = true;
    cfg.fallback_git_name = "StowLock Test".into();
    cfg.fallback_git_email = "test@example.invalid".into();
    cfg.save(&paths).unwrap();
    let sb = crate::fixtures::Sandbox::new(&d.path().join("sb")).unwrap();
    // The first one's check takes a moment, so the second must wait its turn.
    let slow = sb.zip(
        "slow-one-v1.0.0.zip",
        &[
            ("main.py", b"print('hi')\n", 0o644),
            (
                "test_slow.py",
                b"import time\n\ndef test_slow():\n    time.sleep(2)\n",
                0o644,
            ),
        ],
    );
    let quick = sb.zip(
        "quick-two-v2.0.0.zip",
        &[("main.py", b"print('two')\n", 0o644)],
    );

    let p2 = paths.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 860.0))
        .build_eframe(move |cc| App::new(cc, p2, Logger::new(None), None, None));
    wait_until(&mut h, "start-up checks", |a| a.env.checked);
    {
        let a = h.state_mut();
        a.env.git = true;
        a.env.gh = true;
        a.env.login = Some("selftest-user".into());
        a.gh = Arc::new(crate::github::FakeGh::new(&d.path().join("gh")));
        a.build_poll = (0, 1);
    }
    steps(&mut h, 2);

    // Two zips: the second gets its own row, and the first keeps going.
    h.state_mut().load_zip(slow.clone());
    steps(&mut h, 2);
    // The first project is still being checked when the second is staged
    // (pretended here, so the test doesn't depend on the computer's speed:
    // a fast one finishes the first check before the second click).
    let first_id = h.state().slot_id;
    click_button(&mut h, "Stage & check");
    wait_until(&mut h, "the first check", |a| {
        a.with_slot_ref(first_id, |s, busy| s.checks.is_some() && busy.is_none())
    });
    steps(&mut h, 2);
    // Its pop-up (when its tests could run here): Later.
    if h.query_all_by_label_contains("Review slow-one").count() > 0 {
        click_button(&mut h, "Later");
    }
    h.state_mut().load_zip(quick.clone());
    steps(&mut h, 3);
    assert_eq!(h.state().slot_views().len(), 2, "both are in the list");
    assert_eq!(h.state().slot_count(), h.state().slot_views().len());
    assert_eq!(
        h.state().session.slug,
        "quick-two",
        "the new one is on screen"
    );
    h.state_mut().pretend_checking(first_id, true);
    // One check at a time: the second waits in line.
    click_button(&mut h, "Stage & check");
    assert!(
        h.state().session.queued.is_some(),
        "it should wait its turn"
    );
    assert!(h
        .query_by_label_contains("Waiting: starts after slow-one")
        .is_some());
    // The list in the sidebar names both, with where each is.
    assert!(h.query_all_by_label_contains("slow-one: Checking").count() > 0);
    assert!(h.query_all_by_label_contains("quick-two: Waiting").count() > 0);
    // The first one finishes: the second starts by itself.
    h.state_mut().pretend_checking(first_id, false);
    // When the first is done, the second starts by itself; both end ready.
    wait_until(&mut h, "both checked", |a| {
        a.slot_views()
            .iter()
            .all(|v| v.state == slots::SlotState::Ready)
    });
    // Both ready at once: one pop-up lists both.
    h.state_mut().ready.insert(0, first_id);
    steps(&mut h, 2);
    assert!(
        h.query_all_by_label_contains("2 projects are ready to push")
            .count()
            > 0,
        "one pop-up for both"
    );
    click_button(&mut h, "Later");
    assert!(h.state().ready.is_empty());
    // Each project's log lines and runs are its own.
    let log = h.state().log.clone();
    assert!(log.entries().iter().any(|e| e.project == "slow-one"));
    assert!(log.entries().iter().any(|e| e.project == "quick-two"));
    assert!(log
        .runs_for(Some("slow-one"))
        .iter()
        .all(|r| r.project != "quick-two"));
    // Each run is named for its own project (two loaded at once used to
    // share one run, filed under whichever loaded last).
    for (me, other) in [("slow-one", "quick-two"), ("quick-two", "slow-one")] {
        let runs = log.runs_for(Some(me));
        assert!(!runs.is_empty(), "{me} has no run");
        assert!(
            runs.iter()
                .all(|r| r.label.contains(me) && !r.label.contains(other)),
            "{me}'s runs: {:?}",
            runs.iter().map(|r| &r.label).collect::<Vec<_>>()
        );
    }
    // Switching shows the other one; Alt+Down goes round the list.
    let first = h.state().slot_views()[0].id;
    h.state_mut().select_slot(first);
    steps(&mut h, 2);
    assert_eq!(h.state().session.slug, "slow-one");
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowDown);
    steps(&mut h, 2);
    assert_eq!(h.state().session.slug, "quick-two");
    // Everything going on lists both.
    h.state_mut().tab = Tab::Overview;
    steps(&mut h, 2);
    assert!(h.query_by_label_contains("2 projects").is_some());
    // A newer zip of a checked project asks before replacing it.
    h.state_mut().load_zip(slow.clone());
    steps(&mut h, 2);
    assert!(h
        .query_by_label_contains("slow-one is already in the list")
        .is_some());
    click_button(&mut h, "Keep both");
    assert_eq!(h.state().slot_views().len(), 3);
    assert_eq!(h.state().slot_count(), h.state().slot_views().len());
    // Remove from list takes it off; nothing else changes.
    let id = h.state().slot_id;
    h.state_mut().remove_slot(id);
    steps(&mut h, 2);
    assert_eq!(h.state().slot_views().len(), 2);
    assert_eq!(h.state().slot_count(), h.state().slot_views().len());

    // Both ready: the pop-up's main button reviews them together, even when
    // only one is new in the pop-up (Later was said to the other).
    let ids: Vec<u64> = h.state().slot_views().iter().map(|v| v.id).collect();
    h.state_mut().ready = vec![ids[1]];
    steps(&mut h, 3);
    assert!(h.query_by_label_contains("Push 2 projects").is_some());
    // …and lists the one said Later to, so the list matches the count.
    assert!(h.query_by_label_contains("Review slow-one").is_some());
    assert!(h.query_by_label_contains("Review quick-two").is_some());
    // One with a blocker can't be ticked, and isn't counted.
    let slow_id = ids[0];
    h.state_mut()
        .with_slot(slow_id, |a| a.session.tag = "not a version".into());
    steps(&mut h, 2);
    // The list says it's blocked, not "Ready to push".
    let slow_state = h
        .state()
        .slot_views()
        .into_iter()
        .find(|v| v.id == slow_id)
        .unwrap()
        .state;
    assert!(
        matches!(slow_state, slots::SlotState::Blocked(_)),
        "{slow_state:?}"
    );
    assert!(h.query_all_by_label_contains("slow-one: Blocked").count() > 0);
    // Only one is ready now, so no "Review all"; Ctrl+K's Push all still
    // opens the ready pop-up, with the blocked one listed and not ticked.
    h.state_mut().run_cmd(help::Cmd::PushAll);
    steps(&mut h, 2);
    assert_eq!(h.state().ready.len(), 2, "both in the pop-up");
    assert!(h.state().batch.in_popup);
    assert_eq!(h.state().batch.rows.len(), 2);
    let blocked = h
        .state()
        .batch
        .rows
        .iter()
        .find(|r| r.slug == "slow-one")
        .unwrap()
        .clone();
    assert!(
        blocked.blocker.is_some() && !blocked.will_push(),
        "{blocked:?}"
    );
    assert!(h.query_by_label_contains("Push 1 project").is_some());
    // Esc with Ctrl+K open closes only Ctrl+K, not the page as well.
    h.state_mut().palette = Some(help::Palette::default());
    steps(&mut h, 2);
    h.key_press(egui::Key::Escape);
    steps(&mut h, 2);
    assert!(h.state().palette.is_none());
    assert!(!h.state().ready.is_empty(), "one Esc, one thing closed");
    // Close the pop-up, unblock it, and open it again (from the command
    // palette's command): both now.
    h.key_press(egui::Key::Escape);
    steps(&mut h, 2);
    // A pop-up holding only blocked projects has nothing to push: it closes.
    {
        let blocked_id = h
            .state()
            .slot_views()
            .into_iter()
            .find(|v| matches!(v.state, slots::SlotState::Blocked(_)))
            .map(|v| v.id)
            .unwrap();
        h.state_mut().ready = vec![blocked_id];
    }
    steps(&mut h, 2);
    assert!(
        h.state().ready.is_empty(),
        "a pop-up of only blocked projects"
    );
    assert!(h.state().ready.is_empty());
    assert_eq!(h.state().tab, Tab::Stage);
    h.state_mut()
        .with_slot(slow_id, |a| a.session.tag = "v1.0.0".into());
    h.state_mut().run_cmd(help::Cmd::PushAll);
    steps(&mut h, 2);
    assert!(h.state().batch.rows.iter().all(|r| r.will_push()));
    // The button waits half a second after the pop-up opens.
    h.state_mut().batch.opened = Some(Instant::now() - Duration::from_secs(1));
    steps(&mut h, 2);
    click_button(&mut h, "Push 2 projects");
    // Opening it again while pushing shows the pushes; it doesn't start a
    // new list (that dropped the ones still waiting).
    assert!(h.state().batch.running);
    h.state_mut().open_push_all();
    assert!(h.state().batch.running);
    assert!(h.state().batch.rows.iter().all(|r| r.state.is_some()));
    wait_until(&mut h, "both pushed", |a| {
        a.batch.finished() && !a.batch.running
    });
    for r in &h.state().batch.rows {
        assert!(
            matches!(r.state, Some(push_all::RowState::Done(_))),
            "{} didn't push: {:?}\n{}",
            r.slug,
            r.state,
            h.state()
                .log
                .entries()
                .iter()
                .filter(|e| e.level == crate::logbook::Level::Error
                    || e.level == crate::logbook::Level::Warn)
                .map(|e| e.line())
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
    // One after another, not at once: each is in History.
    assert_eq!(
        h.state()
            .history
            .pushes
            .iter()
            .filter(|r| r.slug == "slow-one" || r.slug == "quick-two")
            .count(),
        2
    );
}

#[test]
fn builds_are_followed_again_after_a_restart() {
    let _window = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = AppPaths::under(&d.path().join("app"));
    paths.ensure().unwrap();
    let mut cfg = Config::load(&paths);
    cfg.check_for_updates = false;
    cfg.tour_seen = true;
    cfg.save(&paths).unwrap();
    let saved = vec![slots::SavedWatch {
        owner: "selftest-user".into(),
        slug: "sluice".into(),
        tag: Some("v0.13.1".into()),
        commit: "abc123".into(),
        local_passed: true,
        saved_at: chrono::Local::now().timestamp(),
    }];
    util::write_json(&paths.state_dir.join("builds.json"), &saved).unwrap();
    let p2 = paths.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 860.0))
        .build_eframe(move |cc| App::new(cc, p2, Logger::new(None), None, None));
    steps(&mut h, 3);
    let rows = h.state().slot_views();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].slug, "sluice");
    assert!(
        !h.state().session.resumed,
        "Stage starts empty, the build waits in the list"
    );
}

#[test]
fn every_settings_section_can_be_reached_from_the_list() {
    use egui_kittest::kittest::NodeT;
    let _window = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = AppPaths::under(&d.path().join("app"));
    paths.ensure().unwrap();
    let mut cfg = Config::load(&paths);
    cfg.workspace_dir = d.path().join("ws").display().to_string();
    cfg.check_for_updates = false;
    cfg.tour_seen = true;
    cfg.save(&paths).unwrap();
    let p2 = paths.clone();
    // The window size people have: the last sections used to be out of reach.
    let mut h = Harness::builder()
        .with_size(egui::vec2(1120.0, 800.0))
        .build_eframe(move |cc| App::new(cc, p2, Logger::new(None), None, None));
    wait_until(&mut h, "start-up checks", |a| a.env.checked);
    h.state_mut().tab = Tab::Settings;
    steps(&mut h, 4);
    assert!(
        h.state().settings_side,
        "a wide window lists the sections down the side"
    );
    for (name, heading) in [
        ("Updates", "UPDATES"),
        ("Appearance", "APPEARANCE"),
        ("GitHub account", "GITHUB ACCOUNT"),
        ("Folders & defaults", "FOLDERS & DEFAULTS"),
        ("Checks", "CHECKS BEFORE PUSHING"),
        ("Privacy", "PRIVACY"),
        ("Help", "HELP"),
        ("About", "ABOUT"),
    ] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, name)
            .click_accesskit();
        // Scrolling there is animated.
        for _ in 0..40 {
            h.step();
        }
        assert_eq!(
            h.state().settings_seen,
            name,
            "{name} isn't lit after clicking it"
        );
        let top = h
            .get_by_label(heading)
            .accesskit_node()
            .bounding_box()
            .map(|r| r.y0)
            .unwrap_or(f64::MAX);
        assert!(top < 200.0, "{name} didn't come to the top (at {top})");
    }
}
