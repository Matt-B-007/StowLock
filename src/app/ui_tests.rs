// SPDX-License-Identifier: GPL-3.0-or-later
//! Click-through tests: the real app in the real window (without a screen),
//! driven by clicking its buttons through the accessibility tree, as a
//! screen reader would. GitHub is the local stand-in, so nothing ever
//! reaches the real GitHub.
use super::*;
use crate::app::slots::SlotState;
use crate::gui::{KeyPress, MainWindow, Shell};
use i_slint_backend_testing::{ElementHandle, ElementRoot};
use slint::ComponentHandle;
use std::cell::{Ref, RefCell, RefMut};
use std::rc::Rc;

/// The window tests take turns (each sets up a whole app and its folders).
static ONE_WINDOW_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_window() -> std::sync::MutexGuard<'static, ()> {
    ONE_WINDOW_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// A test's own settings and workspace (in `d`), with what every window test
/// wants (no update checks, no tour, a name for commits); `tweak` for the rest.
fn test_paths(d: &std::path::Path, tweak: impl FnOnce(&mut Config)) -> AppPaths {
    let paths = AppPaths::under(&d.join("app"));
    paths.ensure().unwrap();
    let mut cfg = Config::load(&paths);
    cfg.workspace_dir = d.join("ws").display().to_string();
    cfg.check_for_updates = false;
    // Nor `rustup check`: what this computer's Rust is (and the network)
    // mustn't change what's on screen.
    cfg.rust_update_check = false;
    cfg.tour_seen = true;
    cfg.fallback_git_name = "StowLock Test".into();
    cfg.fallback_git_email = "test@example.invalid".into();
    tweak(&mut cfg);
    cfg.save(&paths).unwrap();
    paths
}

/// Signed in to a stand-in GitHub (git and gh "installed").
fn sign_in(h: &mut Harness, d: &std::path::Path, login: &str) {
    let mut a = h.state_mut();
    a.env.git = true;
    a.env.gh = true;
    a.env.login = Some(login.into());
    a.gh = Arc::new(crate::github::FakeGh::new(&d.join("gh")));
}

/// Something the window sent back, waiting for the next frame.
enum Sent {
    Act(String),
    Edit(String, String),
    CloseModal,
}

/// The app in its window, without a screen.
struct Harness {
    shell: Rc<RefCell<Shell<App>>>,
    w: MainWindow,
    sent: Rc<RefCell<Vec<Sent>>>,
    /// Esc was pressed: if no shortcut takes it, it closes the pop-up (as
    /// the window does).
    escape: bool,
}

impl Harness {
    fn new(app: App, width: f32, height: f32) -> Self {
        i_slint_backend_testing::init_no_event_loop();
        let w = MainWindow::new().expect("the window");
        let shell = Rc::new(RefCell::new(Shell::new(app)));
        shell.borrow().regions.attach(&w);
        let sent: Rc<RefCell<Vec<Sent>>> = Rc::default();
        {
            let s = sent.clone();
            w.on_act(move |id| s.borrow_mut().push(Sent::Act(id.to_string())));
        }
        {
            let s = sent.clone();
            w.on_edit(move |id, v| {
                s.borrow_mut()
                    .push(Sent::Edit(id.to_string(), v.to_string()))
            });
        }
        {
            let s = sent.clone();
            w.on_close_modal(move || s.borrow_mut().push(Sent::CloseModal));
        }
        w.on_key(|_, _, _, _| false);
        w.window().set_size(slint::LogicalSize::new(width, height));
        w.show().expect("shown");
        Harness {
            shell,
            w,
            sent,
            escape: false,
        }
    }

    /// One frame: what the window sent, then the app draws again.
    fn step(&mut self) {
        let sent: Vec<Sent> = self.sent.borrow_mut().drain(..).collect();
        {
            let mut sh = self.shell.borrow_mut();
            for m in sent {
                match m {
                    Sent::Act(id) => sh.ev.click(&id),
                    Sent::Edit(id, v) => {
                        sh.ev.edits.insert(id, v);
                    }
                    Sent::CloseModal => {
                        let id = sh
                            .last
                            .modal
                            .as_ref()
                            .map(|m| m.close_id.clone())
                            .unwrap_or_default();
                        if !id.is_empty() {
                            sh.ev.click(&id);
                        }
                    }
                }
            }
        }
        let _ = self.shell.borrow_mut().frame(&self.w);
        if std::mem::take(&mut self.escape) {
            let sh = self.shell.borrow();
            if !sh.last.key_used && sh.last.modal.as_ref().is_some_and(|m| !m.sticky) {
                self.sent.borrow_mut().push(Sent::CloseModal);
            }
        }
        // What the window does after a frame (its change handlers: scrolling
        // to a section) runs as it would between frames on screen.
        slint::platform::update_timers_and_animations();
        let _ = self.w.get_main_scroll();
        let _ = self.w.get_page_content_height();
    }

    fn state(&self) -> Ref<'_, App> {
        Ref::map(self.shell.borrow(), |s| &s.app)
    }

    fn state_mut(&self) -> RefMut<'_, App> {
        RefMut::map(self.shell.borrow_mut(), |s| &mut s.app)
    }

    /// Everything in view with a name containing `text`.
    fn in_view(&self, text: &str) -> Vec<ElementHandle> {
        let text = text.to_string();
        self.w
            .root_element()
            .query_descendants()
            .match_predicate(move |e| {
                e.accessible_label()
                    .is_some_and(|l| l.contains(text.as_str()))
            })
            .find_all()
    }

    /// Everything with a name containing `text`: what's in view, else the
    /// page is scrolled down until it shows (as a person would), and stays
    /// there.
    fn query_all_by_label_contains(&self, text: &str) -> std::vec::IntoIter<ElementHandle> {
        let found = self.in_view(text);
        if !found.is_empty() {
            return found.into_iter();
        }
        let start = self.w.get_main_scroll();
        let view = self.w.get_page_height().max(100.0);
        let total = self.w.get_page_content_height();
        let mut y = 0.0;
        while y <= total {
            self.w.set_main_scroll(-y);
            let found = self.in_view(text);
            if !found.is_empty() {
                return found.into_iter();
            }
            y += view * 0.8;
        }
        self.w.set_main_scroll(start);
        Vec::new().into_iter()
    }

    fn get_all_by_label_contains(&self, text: &str) -> std::vec::IntoIter<ElementHandle> {
        self.query_all_by_label_contains(text)
    }

    fn query_by_label_contains(&self, text: &str) -> Option<ElementHandle> {
        self.query_all_by_label_contains(text).next()
    }

    /// A key pressed (StowLock's shortcuts).
    fn key(&mut self, text: &str, ctrl: bool, alt: bool) {
        if text == crate::gui::keys::ESCAPE {
            self.escape = true;
        }
        self.shell.borrow_mut().keys.push(KeyPress {
            text: text.into(),
            ctrl,
            shift: false,
            alt,
        });
    }

    /// Type into the field called `name` (as if typed there).
    fn type_into(&mut self, name: &str, text: &str) {
        let id = self
            .shell
            .borrow()
            .last
            .all_rows()
            .flat_map(|r| r.items.iter())
            .find(|i| i.kind == "input" && i.text == name)
            .map(|i| i.id.clone())
            .unwrap_or_else(|| panic!("no field called {name}"));
        self.sent.borrow_mut().push(Sent::Edit(id, text.into()));
    }

    /// Buttons, switches and tick boxes with no name a screen reader can say.
    fn unnamed_widgets(&self) -> Vec<String> {
        use i_slint_backend_testing::AccessibleRole as R;
        self.w
            .root_element()
            .query_descendants()
            .match_predicate(|e| {
                matches!(e.accessible_role(), Some(R::Button) | Some(R::Checkbox))
                    && e.accessible_label().is_none_or(|l| l.trim().is_empty())
            })
            .find_all()
            .into_iter()
            .map(|e| format!("{:?} {:?}", e.accessible_role(), e.id()))
            .collect()
    }

    fn light(&self) -> bool {
        self.w.global::<crate::gui::Theme>().get_light()
    }
}

fn is_disabled(e: &ElementHandle) -> bool {
    e.accessible_enabled() == Some(false)
}

fn wait_until(h: &mut Harness, what: &str, f: impl Fn(&App) -> bool) {
    for _ in 0..1500 {
        h.step();
        if f(&h.state()) {
            h.step();
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let a = h.state();
    panic!(
        "timed out waiting for {what} (busy: {:?}, checks: {:?})",
        a.busy.as_ref().map(|b| format!("{b:?}")),
        a.session.checks.as_ref().map(|c| c.tests.summary.clone())
    );
}

fn steps(h: &mut Harness, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

/// Click the button (or switch, or tick box) whose name contains `text`.
fn click_button(h: &mut Harness, text: &str) {
    use i_slint_backend_testing::AccessibleRole as R;
    let n = h
        .query_all_by_label_contains(text)
        .find(|n| matches!(n.accessible_role(), Some(R::Button) | Some(R::Checkbox)))
        .unwrap_or_else(|| {
            let st = h.state();
            panic!(
                "no button named like \"{text}\" (ready {:?}, confirm {}, palette {}, tour {:?})",
                st.ready,
                st.session.confirm,
                st.palette.is_some(),
                st.tour_step
            )
        });
    n.invoke_accessible_default_action();
    steps(h, 2);
}

/// Click the button called exactly `name`.
fn click_exact(h: &mut Harness, name: &str) {
    use i_slint_backend_testing::AccessibleRole as R;
    let n = h
        .query_all_by_label_contains(name)
        .find(|n| {
            n.accessible_label().as_deref() == Some(name)
                && matches!(n.accessible_role(), Some(R::Button) | Some(R::Checkbox))
        })
        .unwrap_or_else(|| panic!("nothing called {name}"));
    n.invoke_accessible_default_action();
    steps(h, 2);
}

fn click_nav(h: &mut Harness, label: &str) {
    click_exact(h, label);
}

#[test]
fn click_through_the_app() {
    let _window = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |cfg| {
        cfg.theme = "dark".into();
        // The Stage & check button is what's tested (the automatic start has its own test).
        cfg.auto_check = false;
    });
    let zip = crate::fixtures::Sandbox::new(&d.path().join("sb"))
        .unwrap()
        .zip(
            "demo-app-v0.2.0.zip",
            &[("main.py", b"print('hi')\n", 0o644)],
        );

    let p2 = paths.clone();
    let mut h = Harness::new(
        App::new(Waker::none(), p2, Logger::new(None), None, None),
        1280.0,
        860.0,
    );
    // Let the start-up checks finish, then sign in to the stand-in GitHub.
    wait_until(&mut h, "start-up checks", |a| a.env.checked);
    sign_in(&mut h, d.path(), "selftest-user");
    {
        let mut a = h.state_mut();
        a.build_poll = (0, 1);
    }
    steps(&mut h, 2);

    // Every screen opens from the sidebar.
    for (nav, marker) in [
        ("Projects", "Drop a project zip anywhere"),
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
    // (Pick the channel this build isn't on already: a stable build starts
    // on Stable, a beta on Beta.)
    let other = if h.state().config.beta_updates() {
        "Stable"
    } else {
        "Beta"
    };
    click_exact(&mut h, other);
    assert_eq!(h.state().config.update_channel, other.to_lowercase());
    click_exact(&mut h, "Light");
    steps(&mut h, 1);
    assert!(h.light(), "Light theme didn't apply");
    click_exact(&mut h, "Dark");
    steps(&mut h, 1);
    assert!(!h.light());

    // Stage & check a zip.
    click_nav(&mut h, "Projects");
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
        let mut a = h.state_mut();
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
        is_disabled(&push),
        "the review page could push past a blocker"
    );
    // The review page says why (and the list's row too).
    assert!(h.query_all_by_label_contains("Blocked:").count() > 0);
    {
        let mut a = h.state_mut();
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
        let mut a = h.state_mut();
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
        // A new public repo: nobody has an older version of it.
        h.query_by_label_contains("Anyone who finds the repo")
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
        .query_by_label_contains("Running · step 2 of 2 · cargo test")
        .is_some());
    let left = h.state().slot_views()[0].state.words();
    assert!(
        left.starts_with("GitHub build · 7:") || left.starts_with("GitHub build · 8:"),
        "{left}"
    );
    // Then it fails.
    std::fs::write(
        d.path().join("gh/build.json"),
        r#"{"state":"failed","step":"arch (cargo test --locked)","log":"test x ... FAILED"}"#,
    )
    .unwrap();

    // Finished state: no "already exists" warning, the next steps instead.
    assert!(h.query_by_label_contains("View on GitHub").is_some());
    assert!(h.query_by_label_contains("Load a zip").is_some());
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
    click_exact(&mut h, "More");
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
    click_nav(&mut h, "Projects");
    click_button(&mut h, "All releases");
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
    // This time, push straight from the bottom bar: the pop-up shows it
    // going through (and asks first, for a new public repo).
    assert!(h.state().ready.is_empty(), "a pop-up as well as the card");
    // (No version this time, so the button says just that. It waits a
    // second after the checks finish: a click before that does nothing.)
    h.state_mut().session.checked_at = Some(Instant::now());
    steps(&mut h, 1);
    click_button(&mut h, "Push to GitHub");
    steps(&mut h, 1);
    assert!(!h.state().batch.in_popup, "Push went off too soon");
    std::thread::sleep(Duration::from_millis(1100));
    steps(&mut h, 2);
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
        let mut a = h.state_mut();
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
        assert!(h.query_by_label_contains("It's in All releases").is_some());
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
    let mut h = Harness::new(
        App::new(Waker::none(), p2, Logger::new(None), None, None),
        1280.0,
        860.0,
    );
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
    h.key("k", true, false);
    steps(&mut h, 2);
    assert!(h.state().palette.is_some(), "Ctrl+K opens the palette");
    h.type_into("Find a command", "health");
    steps(&mut h, 2);
    h.key(crate::gui::keys::ENTER, false, false);
    steps(&mut h, 3);
    assert!(h.state().palette.is_none());
    assert_eq!(h.state().tab, Tab::Health, "Enter ran the command");

    // Ctrl+1 and Ctrl+, go to tabs.
    h.key("1", true, false);
    steps(&mut h, 2);
    assert_eq!(h.state().tab, Tab::Projects);
    h.key(",", true, false);
    steps(&mut h, 2);
    assert_eq!(h.state().tab, Tab::Settings);

    // F1 lists the shortcuts; Esc closes it.
    h.key(crate::gui::keys::F1, false, false);
    steps(&mut h, 2);
    assert!(h.query_by_label_contains("Find any command").is_some());
    h.key(crate::gui::keys::ESCAPE, false, false);
    steps(&mut h, 2);
    assert!(!h.state().show_shortcuts);

    // The Help menu offers the tour again.
    click_nav(&mut h, "Settings");
    click_button(&mut h, "Take the tour");
    assert_eq!(h.state().tour_step, Some(0));
    h.key(crate::gui::keys::ESCAPE, false, false);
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
    let mut h = Harness::new(
        App::new(Waker::none(), p2, Logger::new(None), None, None),
        1280.0,
        2400.0,
    );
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
    let paths = test_paths(d.path(), |cfg| {
        cfg.theme = "dark".into();
        // The Stage & check button is what's tested (the automatic start has its own test).
        cfg.auto_check = false;
    });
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
    let mut h = Harness::new(
        App::new(Waker::none(), p2, Logger::new(None), None, None),
        1280.0,
        860.0,
    );
    wait_until(&mut h, "start-up checks", |a| a.env.checked);
    sign_in(&mut h, d.path(), "selftest-user");
    {
        let mut a = h.state_mut();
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
    // Projects names both, with where each is.
    h.state_mut().tab = Tab::Projects;
    steps(&mut h, 2);
    assert!(h.query_by_label_contains("Cancel slow-one").is_some());
    assert!(h.query_by_label_contains("Cancel quick-two").is_some());
    h.state_mut().tab = Tab::Stage;
    steps(&mut h, 1);
    let words: Vec<String> = h
        .state()
        .slot_views()
        .iter()
        .map(|v| v.state.words())
        .collect();
    assert!(words[0].starts_with("Checking"), "{words:?}");
    assert_eq!(words[1], "Waiting for its turn");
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
    h.key(crate::gui::keys::DOWN, false, true);
    steps(&mut h, 2);
    assert_eq!(h.state().session.slug, "quick-two");
    // Everything going on lists both.
    h.state_mut().tab = Tab::Projects;
    steps(&mut h, 2);
    assert!(h
        .query_by_label_contains("Remove slow-one from the list")
        .is_some());
    assert!(h
        .query_by_label_contains("Remove quick-two from the list")
        .is_some());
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
    assert!(slow_state.words().starts_with("Blocked"));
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
    h.key(crate::gui::keys::ESCAPE, false, false);
    steps(&mut h, 2);
    assert!(h.state().palette.is_none());
    assert!(!h.state().ready.is_empty(), "one Esc, one thing closed");
    // Close the pop-up, unblock it, and open it again (from the command
    // palette's command): both now.
    h.key(crate::gui::keys::ESCAPE, false, false);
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
    assert_eq!(h.state().tab, Tab::Projects);
    h.state_mut()
        .with_slot(slow_id, |a| a.session.tag = "v1.0.0".into());
    h.state_mut().run_cmd(help::Cmd::PushAll);
    steps(&mut h, 2);
    assert!(
        h.state().batch.rows.iter().all(|r| r.will_push()),
        "{:?}",
        h.state()
            .batch
            .rows
            .iter()
            .map(|r| (
                r.slug.clone(),
                r.ticked,
                r.blocker.clone(),
                r.caution.clone(),
                r.ack
            ))
            .collect::<Vec<_>>()
    );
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
    let paths = test_paths(d.path(), |cfg| {
        // The Stage & check button is what's tested (the automatic start has its own test).
        cfg.auto_check = false;
    });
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
    let mut h = Harness::new(
        App::new(Waker::none(), p2, Logger::new(None), None, None),
        1280.0,
        860.0,
    );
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
    let _window = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |cfg| {
        // The Stage & check button is what's tested (the automatic start has its own test).
        cfg.auto_check = false;
    });
    let p2 = paths.clone();
    // The window size people have: the last sections used to be out of reach.
    let mut h = Harness::new(
        App::new(Waker::none(), p2, Logger::new(None), None, None),
        1120.0,
        800.0,
    );
    wait_until(&mut h, "start-up checks", |a| a.env.checked);
    h.state_mut().tab = Tab::Settings;
    steps(&mut h, 4);
    assert!(
        h.state().settings_side,
        "a wide window lists the sections down the side"
    );
    for (name, heading) in [
        ("Updates", "Updates"),
        ("Appearance", "Appearance"),
        ("GitHub account", "GitHub account"),
        ("Folders & defaults", "Folders & defaults"),
        ("Checks", "Checks before pushing"),
        ("Privacy", "Privacy"),
        ("Help", "Help"),
        ("About", "About"),
    ] {
        // In the side list (the narrow page has the same names as links).
        let item = h
            .query_all_by_label_contains(name)
            .find(|n| {
                n.accessible_label().as_deref() == Some(name)
                    && n.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Button)
            })
            .unwrap_or_else(|| panic!("{name} isn't in the list"));
        item.invoke_accessible_default_action();
        steps(&mut h, 3);
        assert_eq!(
            h.state().settings_picked,
            Some(name),
            "{name} isn't lit after clicking it"
        );
        let heading_el = h
            .query_all_by_label_contains(heading)
            .find(|n| {
                n.accessible_label().as_deref() == Some(heading)
                    && n.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Text)
                    // On the page, not in the list down its left.
                    && n.absolute_position().x > 236.0 + 214.0
            })
            .unwrap_or_else(|| panic!("no heading {heading}"));
        let top = heading_el.absolute_position().y;
        assert!(top < 200.0, "{name} didn't come to the top (at {top})");
    }
}

#[test]
fn a_website_project_is_checked_before_its_push() {
    let _window = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |cfg| {
        // The Stage & check button is what's tested (the automatic start has its own test).
        cfg.auto_check = false;
    });
    let sb = crate::fixtures::Sandbox::new(&d.path().join("sb")).unwrap();
    let good = sb.zip(
        "my-site-v1.0.0.zip",
        &[
            (
                "index.html",
                b"<a href=\"about.html\">About</a><link href=\"style.css\" rel=\"stylesheet\">\n",
                0o644,
            ),
            ("about.html", b"<a href=\"index.html\">Home</a>\n", 0o644),
            ("style.css", b"body { margin: 0 }\n", 0o644),
        ],
    );
    let broken = sb.zip(
        "other-site-v1.0.1.zip",
        &[
            ("index.html", b"<a href=\"about.html\">About</a>\n", 0o644),
            ("style.css", b"body { margin: 0 }\n", 0o644),
        ],
    );
    let p2 = paths.clone();
    let mut h = Harness::new(
        App::new(Waker::none(), p2, Logger::new(None), None, None),
        1280.0,
        860.0,
    );
    wait_until(&mut h, "start-up checks", |a| a.env.checked);
    sign_in(&mut h, d.path(), "selftest-user");
    steps(&mut h, 2);

    // A site whose links all lead somewhere: ready to push, and the checks
    // say what they looked at.
    h.state_mut().load_zip(good);
    steps(&mut h, 3);
    click_button(&mut h, "Stage & check");
    wait_until(&mut h, "checks", |a| {
        a.session.checks.is_some() && a.busy.is_none()
    });
    steps(&mut h, 2);
    let summary = h
        .state()
        .session
        .checks
        .as_ref()
        .unwrap()
        .tests
        .summary
        .clone();
    assert!(summary.contains("2 pages"), "{summary}");
    assert!(h.query_by_label_contains("Push v1.0.0 to GitHub").is_some());

    // A link to a page that isn't there: the push is held, and it says why.
    let id = h.state().slot_id;
    h.state_mut().remove_slot(id);
    steps(&mut h, 2);
    h.state_mut().load_zip(broken);
    steps(&mut h, 3);
    click_button(&mut h, "Stage & check");
    wait_until(&mut h, "checks", |a| {
        a.session
            .checks
            .as_ref()
            .is_some_and(|c| c.tests.summary.contains("broken link"))
            && a.busy.is_none()
    });
    steps(&mut h, 2);
    assert!(h.query_by_label_contains("Push v1.0.1 to GitHub").is_none());
    assert!(h.get_all_by_label_contains("1 broken link").count() > 0);
}

fn a_secret() -> crate::secrets::Hit {
    crate::secrets::Hit {
        file: "main.py".into(),
        line: 12,
        kind: "GitHub token".into(),
        masked: "ghp_****".into(),
        id: "x".into(),
    }
}

/// What needs you never looks like it went well: a secret found is said as
/// one, with its file and what to do in sight; a failed GitHub build comes
/// first, and stays failed after its card is closed.
#[test]
fn trouble_is_said_plainly() {
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |_| {});
    let mut a = App::new(Waker::none(), paths, Logger::new(None), None, None);
    a.env.git = true;
    a.env.gh = true;
    a.env.login = Some("me".into());
    a.session.owner = "me".into();
    a.session.slug = "app".into();
    a.session.private = true;
    a.session.zip = Some(d.path().join("app.zip"));
    let dir = d.path().join("ws/app");
    std::fs::create_dir_all(&dir).unwrap();
    a.session.stage = Some(Arc::new(StageResult {
        dir,
        ..Default::default()
    }));
    let checks = |secrets| {
        Some(Arc::new(Checks {
            tests: crate::preflight::TestResult {
                status: TestStatus::Passed,
                summary: "Passed: 1 test passed".into(),
                tail: String::new(),
                duration: Duration::from_secs(1),
                hint: None,
            },
            partial: false,
            secrets,
            ignored_secrets: 0,
        }))
    };
    let state = |a: &App| a.slot_views()[0].state.clone();
    let step = |a: &App, name: &str| a.flow().iter().find(|(n, _)| *n == name).unwrap().1;
    let stage = |a: &mut App, click: Option<&str>| {
        let mut ev = doc::Events::default();
        if let Some(c) = click {
            ev.click(c);
        }
        let mut d = Doc::new("main", &mut ev, 900.0);
        a.stage_tab(&mut d);
        d.into_rows()
    };
    let words = |rows: &[doc::RowSpec]| -> Vec<String> {
        rows.iter()
            .flat_map(|r| {
                r.items
                    .iter()
                    .map(|i| i.text.clone())
                    .chain([r.text.clone()])
            })
            .filter(|t| !t.is_empty())
            .collect()
    };

    a.session.checks = checks(vec![a_secret()]);
    assert_eq!(state(&a).words(), "Possible secret found");
    assert_eq!(state(&a).tone(), doc::ERROR);
    assert_eq!(step(&a, "Check"), crate::ui::Flow::Failed);
    let rows = stage(&mut a, None);
    let said = words(&rows);
    for want in [
        "1 possible secret in the files to push",
        "main.py:12",
        "Not a secret",
    ] {
        assert_eq!(
            said.iter().filter(|w| *w == want).count(),
            1,
            "{want}: {said:#?}"
        );
    }
    // "Not a secret" is right there, and clears the way.
    let id = rows
        .iter()
        .flat_map(|r| &r.items)
        .find(|i| i.text == "Not a secret")
        .unwrap()
        .id
        .clone();
    stage(&mut a, Some(&id));
    assert_eq!(state(&a), SlotState::Ready);

    // Pushed, and GitHub's build failed.
    a.session.outcome = Some(PushOutcome {
        tag: Some("v1.0.0".into()),
        ..Default::default()
    });
    a.build = Some(BuildWatch {
        id: 1,
        owner: "me".into(),
        slug: "app".into(),
        tag: Some("v1.0.0".into()),
        commit: String::new(),
        status: Some(crate::github::Build::Failed {
            url: String::new(),
            step: "test".into(),
            log: "error: x".into(),
        }),
        local_passed: true,
        dismissed: false,
        progress: None,
    });
    let said = words(&stage(&mut a, None));
    let at = |w: &str| said.iter().position(|s| s.starts_with(w)).expect(w);
    assert!(
        at("GitHub's build failed") < at("Pushed me/app"),
        "{said:#?}"
    );
    a.build.as_mut().unwrap().dismissed = true;
    assert_eq!(step(&a, "GitHub"), crate::ui::Flow::Failed);

    // Running, ready and done each have their own light.
    let working = SlotState::Working {
        label: "Checking".into(),
        secs: 1,
        left: None,
    };
    let lights = [working, SlotState::Ready, SlotState::Done].map(|s| s.light());
    assert_eq!(lights, ["work", "ok", "done"]);
}

/// The bottom bar has the one main button, always last on its line, and the
/// page above it has none. Cancel never sits where Push turns up.
#[test]
fn the_main_button_stays_in_its_corner() {
    use next_step::Next;
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |_| {});
    let mut a = App::new(Waker::none(), paths, Logger::new(None), None, None);
    a.env.checked = true;
    a.env.git = true;
    a.env.gh = true;
    a.env.login = Some("me".into());
    a.session.owner = "me".into();
    a.session.slug = "app".into();
    a.session.private = true;
    a.session.zip = Some(d.path().join("app.zip"));
    let dir = d.path().join("ws/app");
    std::fs::create_dir_all(&dir).unwrap();
    a.session.stage = Some(Arc::new(StageResult {
        dir,
        ..Default::default()
    }));
    let mut seen: Vec<(&str, Next)> = Vec::new();
    let mut look = |a: &mut App, what: &'static str, says: &str, can: bool| {
        let mut ev = doc::Events::default();
        let mut page = Doc::new("main", &mut ev, 900.0);
        a.stage_tab(&mut page);
        for i in page.into_rows().iter().flat_map(|r| &r.items) {
            assert_ne!(i.kind, "primary", "{what}: the page has \"{}\"", i.text);
        }
        let mut bar = Doc::new("bar", &mut ev, 900.0);
        a.action_bar(&mut bar);
        let rows = bar.into_rows();
        let last = rows.iter().rev().find_map(|r| r.items.last()).unwrap();
        assert_eq!(
            (last.text.as_str(), last.enabled),
            (says, can),
            "{what}: {last:?}"
        );
        seen.push((what, a.next_step()));
        rows
    };
    look(&mut a, "staged", "Run the checks", true);
    a.busy = Some("Checking".into());
    let rows = look(&mut a, "checking", "Push to GitHub", false);
    let words: Vec<&str> = rows
        .iter()
        .flat_map(|r| r.items.iter().map(|i| i.text.as_str()))
        .collect();
    let at = |w: &str| words.iter().position(|x| *x == w).unwrap();
    assert!(at("Cancel") < at("Push to GitHub"), "{words:?}");
    a.busy = None;

    let checks = |status, summary: &str, partial, secrets| {
        Some(Arc::new(Checks {
            tests: crate::preflight::TestResult {
                status,
                summary: summary.into(),
                tail: String::new(),
                duration: Duration::from_secs(1),
                hint: None,
            },
            partial,
            secrets,
            ignored_secrets: 0,
        }))
    };
    let passed = "Passed: 1 test passed";
    a.session.checks = checks(TestStatus::Passed, passed, false, vec![]);
    // Just finished: there, but not to be pressed yet.
    a.session.checked_at = Some(Instant::now());
    look(&mut a, "just passed", "Push to GitHub", false);
    a.session.checked_at = Some(Instant::now() - Duration::from_secs(2));
    look(&mut a, "passed", "Push to GitHub", true);
    a.env.login = None;
    look(&mut a, "signed out", "Sign in to GitHub…", true);
    a.env.login = Some("me".into());

    a.session.checks = checks(TestStatus::Failed, "Failed: 1 failed", false, vec![]);
    look(&mut a, "failed", "Copy for AI", true);
    a.session.checks = checks(
        TestStatus::Failed,
        crate::preflight::SANDBOX_BLOCKED,
        false,
        vec![],
    );
    look(&mut a, "sandbox", "Re-check without the sandbox", true);
    a.session.checks = checks(TestStatus::Cancelled, "Stopped", false, vec![]);
    look(&mut a, "stopped", "Re-check", true);
    a.session.checks = checks(TestStatus::Passed, passed, true, vec![]);
    look(&mut a, "one job only", "Run the full check", true);
    a.session.checks = checks(TestStatus::Passed, passed, false, vec![a_secret()]);
    look(&mut a, "secret", "Load a fixed zip…", true);

    a.session.checks = checks(TestStatus::Passed, passed, false, vec![]);
    a.session.outcome = Some(PushOutcome {
        tag: Some("v1.0.0".into()),
        ..Default::default()
    });
    look(&mut a, "pushed", "Load a zip…", true);
    a.session.outcome = Some(PushOutcome {
        tag: Some("v1.0.0".into()),
        release_failed: Some("HTTP 500".into()),
        ..Default::default()
    });
    look(&mut a, "release not finished", "Finish the release", true);
    assert_eq!(seen.last().unwrap().1, Next::FinishRelease);
}

/// Home: projects being worked on, then everything else. Opening one shows
/// its page and its releases without running anything, and looking at it
/// doesn't make it something you're working on.
#[test]
fn home_lists_projects_and_opens_their_pages() {
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |_| {});
    for n in 0..=7 {
        // (The first is the other project's.)
        History::append(
            &paths,
            PushRecord {
                slug: if n == 0 { "other" } else { "app" }.into(),
                tag: Some(format!("v0.{n}.0")),
                pushed_at: util::now_iso(),
                ..Default::default()
            },
        )
        .unwrap();
    }
    let mut a = App::new(Waker::none(), paths.clone(), Logger::new(None), None, None);
    a.env.checked = true;
    a.env.git = true;
    a.env.gh = true;
    a.env.login = Some("me".into());
    let info = |slug: &str| ProjectInfo {
        slug: slug.into(),
        dir: d.path().join("ws").join(slug),
        stack: crate::detect::Stack::Python,
        badge: "Pushed".into(),
        last_tag: None,
        last_push: None,
        archives: 0,
        remote: None,
    };
    for slug in ["app", "other"] {
        std::fs::create_dir_all(d.path().join("ws").join(slug)).unwrap();
    }
    // Nothing from this computer gets in: its real sign-in and workspace are
    // looked up in the background, and how long that takes varies.
    let (_quiet, rx) = std::sync::mpsc::channel();
    a.rx = rx;
    a.projects = Arc::new(vec![info("app"), info("other")]);
    assert_eq!(a.tab, Tab::Projects, "opens on the list");
    // A frame of the page on screen; `press` clicks what's named so.
    fn page(a: &mut App, press: Option<&str>) -> Vec<String> {
        fn draw(a: &mut App, id: Option<String>) -> Vec<doc::RowSpec> {
            let mut ev = doc::Events::default();
            if let Some(id) = id {
                ev.click(&id);
            }
            let input = FrameIn {
                page_width: 900.0,
                window_width: 1180.0,
                window_height: 820.0,
                ..Default::default()
            };
            let s = a.frame(&mut ev, input);
            s.side.into_iter().chain(s.main).chain(s.bar).collect()
        }
        if let Some(p) = press {
            let id = draw(a, None)
                .iter()
                .flat_map(|r| {
                    let mut v = vec![(r.text.clone(), r.id.clone())];
                    v.extend(r.items.iter().map(|i| (i.sub.clone(), i.id.clone())));
                    v.extend(r.items.iter().map(|i| (i.text.clone(), i.id.clone())));
                    v
                })
                .find(|(t, id)| t == p && !id.is_empty())
                .unwrap_or_else(|| panic!("nothing called {p}"))
                .1;
            draw(a, Some(id));
        }
        draw(a, None)
            .iter()
            .flat_map(|r| {
                let mut v = vec![r.text.clone()];
                v.extend(r.items.iter().map(|i| i.text.clone()));
                v
            })
            .collect()
    }
    a.health = HealthState::default();
    let w = page(&mut a, None);
    let has = |w: &[String], s: &str| w.iter().any(|x| x.contains(s));
    assert!(has(&w, "Your projects · 2"), "{w:?}");
    assert!(!has(&w, "Working on"), "{w:?}");
    assert!(
        !w.iter()
            .any(|x| x == "Stage" || x == "History" || x == "Health"),
        "{w:?}"
    );
    // Its page: releases listed, nothing running.
    let w = page(&mut a, Some("Open app"));
    assert_eq!(a.tab, Tab::Stage);
    assert_eq!(a.session.slug, "app");
    assert!(a.busy.is_none(), "looking at a project ran something");
    assert!(has(&w, "Run the checks"), "{w:?}");
    assert!(has(&w, "v0.7.0") && !has(&w, "v0.1.0"), "{w:?}");
    let w = page(&mut a, Some("Show all 7"));
    assert!(has(&w, "v0.1.0"), "{w:?}");
    // Back: it isn't being worked on.
    let w = page(&mut a, Some("Back to Projects"));
    assert_eq!(a.tab, Tab::Projects);
    assert!(has(&w, "Your projects · 2"), "{w:?}");
    assert_eq!(a.slot_count(), 0);
    // Once it's checked it is, and stays there.
    page(&mut a, Some("Open app"));
    a.session.checks = Some(Arc::new(Checks {
        tests: crate::preflight::TestResult {
            status: TestStatus::Failed,
            summary: "Failed".into(),
            tail: String::new(),
            duration: Duration::from_secs(1),
            hint: None,
        },
        partial: false,
        secrets: vec![],
        ignored_secrets: 0,
    }));
    let w = page(&mut a, Some("Back to Projects"));
    assert!(
        has(&w, "Working on") && has(&w, "Everything else · 1"),
        "{w:?}"
    );
    assert!(has(&w, "See what failed"), "{w:?}");
    // Opening another keeps it, and the sidebar says it needs you.
    let w = page(&mut a, Some("Open other"));
    assert_eq!(a.session.slug, "other");
    assert_eq!(a.slot_count(), 1);
    assert!(w[..3].iter().any(|x| x == "1"), "{:?}", &w[..3]);
    // Something wrong: Health is in the sidebar.
    a.health
        .set("Tools", crate::health::Health::Broken, "test", "");
    assert!(page(&mut a, None).iter().any(|x| x == "Health"));
}

/// A failure shows three buttons; the rest is under More.
#[test]
fn a_failure_has_three_buttons() {
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |_| {});
    let mut a = App::new(Waker::none(), paths, Logger::new(None), None, None);
    a.env.git = true;
    a.env.gh = true;
    a.env.login = Some("me".into());
    a.session.owner = "me".into();
    a.session.slug = "app".into();
    a.session.zip = Some(d.path().join("app.zip"));
    let dir = d.path().join("ws/app");
    std::fs::create_dir_all(&dir).unwrap();
    a.session.stage = Some(Arc::new(StageResult {
        dir,
        ..Default::default()
    }));
    let checks = Checks {
        tests: crate::preflight::TestResult {
            status: TestStatus::Failed,
            summary: "GitHub step \"Run\" failed · 1 failed · jobs: test failed, lint passed"
                .into(),
            tail: "Passed: [lint] Lint\nFailed: [test] Run\nFAILED t.py::a - no\n".into(),
            duration: Duration::from_secs(1),
            hint: None,
        },
        partial: false,
        secrets: vec![],
        ignored_secrets: 0,
    };
    a.session.checks = Some(Arc::new(checks.clone()));
    // The buttons on the card, and a click on one of them.
    let look = |a: &mut App, press: Option<&str>| -> Vec<String> {
        let draw = |a: &mut App, id: Option<String>| {
            let mut ev = doc::Events::default();
            if let Some(id) = id {
                ev.click(&id);
            }
            let mut d = Doc::new("main", &mut ev, 900.0);
            if a.session.outcome.is_some() {
                let w = a.build.clone().unwrap();
                let Some(crate::github::Build::Failed { url, step, log }) = &w.status else {
                    unreachable!()
                };
                a.build_failed_card(&mut d, &w, url, step, log);
            } else {
                let st = a.session.stage.clone().unwrap();
                let c = a.session.checks.clone().unwrap();
                a.check_results(&mut d, &st, &c);
            }
            d.into_rows()
        };
        if let Some(p) = press {
            let id = draw(a, None)
                .iter()
                .flat_map(|r| &r.items)
                .find(|i| i.text == p)
                .expect(p)
                .id
                .clone();
            draw(a, Some(id));
        }
        draw(a, None)
            .iter()
            .flat_map(|r| &r.items)
            .filter(|i| matches!(i.kind, "button" | "danger" | "small" | "link" | "tick"))
            .map(|i| i.text.clone())
            .collect()
    };
    assert_eq!(
        look(&mut a, None),
        ["Load a fixed zip…", "Re-check", "More"]
    );
    let all = look(&mut a, Some("More"));
    for want in [
        "Less",
        "Re-check \"test\" only",
        "Open folder",
        "Copy output",
        "Bug report",
    ] {
        assert!(all.iter().any(|b| b == want), "{want}: {all:?}");
    }
    assert_eq!(look(&mut a, Some("Less")).len(), 3);
    // Ticked, "Push anyway" stays in sight.
    a.session.override_tests = true;
    assert!(look(&mut a, None).len() > 3, "Push anyway is hidden");

    a.session.outcome = Some(PushOutcome {
        tag: Some("v1.0.0".into()),
        ..Default::default()
    });
    a.build = Some(BuildWatch {
        id: 1,
        owner: "me".into(),
        slug: "app".into(),
        tag: Some("v1.0.0".into()),
        commit: String::new(),
        status: Some(crate::github::Build::Failed {
            url: String::new(),
            step: "test".into(),
            log: "error: x".into(),
        }),
        local_passed: true,
        dismissed: false,
        progress: None,
    });
    assert_eq!(
        look(&mut a, None),
        ["Re-run on GitHub", "View the build", "More"]
    );
    let all = look(&mut a, Some("More"));
    for want in ["Delete release and tag…", "Keep it", "Check again"] {
        assert!(all.iter().any(|b| b == want), "{want}: {all:?}");
    }
}

/// A failure says why in plain words, how each job went, and how the tries
/// before it went. Running out of time or stopping isn't a try.
#[test]
fn a_failure_says_why_and_how_the_tries_went() {
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |_| {});
    let mut a = App::new(Waker::none(), paths.clone(), Logger::new(None), None, None);
    a.session.slug = "app".into();
    a.session.zip = Some(d.path().join("app.zip"));
    a.session.stage = Some(Arc::new(StageResult {
        dir: d.path().to_path_buf(),
        ..Default::default()
    }));
    let checks = |status, summary: &str, tail: &str| Checks {
        tests: crate::preflight::TestResult {
            status,
            summary: summary.into(),
            tail: tail.into(),
            duration: Duration::from_secs(1),
            hint: None,
        },
        partial: false,
        secrets: vec![],
        ignored_secrets: 0,
    };
    let words = |a: &mut App| -> Vec<String> {
        let st = a.session.stage.clone().unwrap();
        let c = a.session.checks.clone().unwrap();
        let mut ev = doc::Events::default();
        let mut d = Doc::new("main", &mut ev, 900.0);
        a.check_results(&mut d, &st, &c);
        d.into_rows()
            .iter()
            .flat_map(|r| {
                let mut v = vec![r.text.clone()];
                v.extend(r.items.iter().map(|i| i.text.clone()));
                v
            })
            .collect()
    };
    a.handle(Msg::Checked(checks(
        TestStatus::Failed,
        "GitHub step \"Run\" failed · 3 failed, 4 passed · jobs: test failed, lint passed",
        "Passed: [lint] Lint\nFailed: [test] Run",
    )));
    let w = words(&mut a);
    // Three tests, no names: what's certain, not a guess.
    assert!(
        w.iter().any(|x| x == "3 tests failed in the test job"),
        "{w:?}"
    );
    assert!(!w.iter().any(|x| x.contains("jobs:")), "{w:?}");
    let has = |n: &str| w.iter().any(|x| x.trim_end_matches('\u{a0}') == n);
    assert!(has("lint") && has("test"));
    assert!(
        !w.iter().any(|x| x == "TRIES" || x == "Tries"),
        "one try: {w:?}"
    );
    for (status, summary) in [
        (TestStatus::Cancelled, "Stopped"),
        (TestStatus::Failed, crate::preflight::TIME_LIMIT),
    ] {
        a.handle(Msg::Checked(checks(status, summary, "")));
    }
    a.handle(Msg::Checked(checks(
        TestStatus::Failed,
        "GitHub step \"Install\" failed",
        "Failed: [test] Install\nE: Unable to locate package libfoo",
    )));
    let w = words(&mut a);
    assert!(
        w.iter().any(|x| x == "A package is missing: libfoo"),
        "{w:?}"
    );
    assert!(w.iter().any(|x| x == "1 problem"), "{w:?}");
    assert!(w.iter().any(|x| x == "3 problems"), "{w:?}");
    // Kept for the next time StowLock opens.
    assert_eq!(crate::tries::Tries::load(&paths).of("app").len(), 2);
}

/// Nothing set up yet: Stage has one thing to do, and it isn't Settings.
#[test]
fn the_first_run_asks_for_one_thing() {
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |_| {});
    let mut a = App::new(Waker::none(), paths, Logger::new(None), None, None);
    a.env.checked = true;
    a.env.git = true;
    a.env.gh = true;
    a.env.login = None;
    let draw = |a: &mut App, click: Option<&str>| {
        let mut ev = doc::Events::default();
        if let Some(c) = click {
            ev.click(c);
        }
        let mut d = Doc::new("main", &mut ev, 900.0);
        a.projects_tab(&mut d, false);
        d.into_rows()
    };
    assert_eq!(a.tab, Tab::Projects);
    assert!(a.setting_up());
    let rows = draw(&mut a, None);
    let main: Vec<&str> = rows
        .iter()
        .flat_map(|r| &r.items)
        .filter(|i| i.kind == "primary")
        .map(|i| i.text.as_str())
        .collect();
    assert_eq!(main, ["Sign in with GitHub"]);
    // "Not now" gives the usual page.
    let id = rows
        .iter()
        .flat_map(|r| &r.items)
        .find(|i| i.text == "Not now")
        .unwrap()
        .id
        .clone();
    draw(&mut a, Some(&id));
    assert!(!a.setting_up());
    // Signing in does too.
    a.folds.clear();
    a.env.login = Some("me".into());
    assert!(!a.setting_up());
}

/// Deleting a release from History changes only that release's own cards, not
/// the ones of whatever project is on Stage.
#[test]
fn deleting_an_old_release_leaves_the_new_one_alone() {
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |_| {});
    let mut a = App::new(Waker::none(), paths, Logger::new(None), None, None);
    a.session.owner = "me".into();
    a.session.slug = "app".into();
    a.session.outcome = Some(PushOutcome {
        tag: Some("v2.0.0".into()),
        release_failed: Some("HTTP 500".into()),
        ..Default::default()
    });
    a.build = Some(BuildWatch {
        id: 1,
        owner: "me".into(),
        slug: "app".into(),
        tag: Some("v2.0.0".into()),
        commit: String::new(),
        status: None,
        local_passed: true,
        dismissed: false,
        progress: None,
    });
    let deleted = |slug: &str, tag: &str| {
        let fixed = FixedRelease {
            owner: "me".into(),
            slug: slug.into(),
            tag: tag.into(),
            finished: false,
        };
        Msg::ReleaseFixed(fixed, Ok(()))
    };
    // An older one of this project, and another project's.
    for m in [deleted("app", "v1.0.0"), deleted("other", "v2.0.0")] {
        a.handle(m);
        let o = a.session.outcome.as_ref().unwrap();
        assert_eq!(o.tag.as_deref(), Some("v2.0.0"));
        assert!(o.release_failed.is_some(), "Finish the release is gone");
        assert!(a.build.as_ref().unwrap().tag.is_some());
    }
    // The build ends, but the release still isn't finished: not "Done" (a
    // done project leaves the list after a minute, Finish button and all).
    let state = |a: &App| slots::state_of(&a.session, &a.busy, &a.error, &a.build);
    a.build.as_mut().unwrap().status = Some(crate::github::Build::None);
    assert!(state(&a).needs_you(), "{}", state(&a).words());
    // This one: nothing left to finish or delete.
    a.handle(deleted("app", "v2.0.0"));
    assert!(matches!(state(&a), slots::SlotState::Done));
    let o = a.session.outcome.as_ref().unwrap();
    assert!(o.tag.is_none() && o.release_failed.is_none());
    assert!(a.build.as_ref().unwrap().tag.is_none());
}

/// Pictures of each screen, drawn in memory (not a check: run by hand with
/// `cargo test screens -- --ignored`, then look at /tmp/stowlock-screens).
#[test]
#[ignore]
fn screens() {
    use slint::platform::software_renderer::{
        MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
    };
    // The clock moves with the frames, and stands at the same point of every
    // animation for each picture: the same picture each run.
    struct P(Rc<MinimalSoftwareWindow>, Rc<std::cell::Cell<u64>>);
    impl slint::platform::Platform for P {
        fn create_window_adapter(
            &self,
        ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
            Ok(self.0.clone())
        }
        fn duration_since_start(&self) -> Duration {
            Duration::from_millis(self.1.get())
        }
    }
    let clock = Rc::new(std::cell::Cell::new(0u64));
    // STOWLOCK_SCREENS=check compares with tests/screens; =update keeps
    // these as the new ones (`cargo xtask screens`).
    let mode = std::env::var("STOWLOCK_SCREENS").unwrap_or_default();
    crate::still::ON.set(!mode.is_empty());
    let changed = RefCell::new(Vec::<String>::new());
    let out = std::path::Path::new("/tmp/stowlock-screens");
    std::fs::create_dir_all(out).unwrap();
    let win = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(P(win.clone(), clock.clone()))).unwrap();
    // STOWLOCK_SHOT_SIZE=760x540 for another window size.
    let (wd, ht) = std::env::var("STOWLOCK_SHOT_SIZE")
        .ok()
        .and_then(|s| {
            let (a, b) = s.split_once('x')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        })
        .unwrap_or((1180u32, 820u32));
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |cfg| {
        cfg.rust_update_check = false;
        // The Stage & check button is what's tested (the automatic start has its own test).
        cfg.auto_check = false;
        cfg.install_notice_dismissed = true;
        cfg.theme = std::env::var("STOWLOCK_SHOT_THEME").unwrap_or_else(|_| "dark".into());
    });
    let zip = crate::fixtures::Sandbox::new(&d.path().join("sb"))
        .unwrap()
        .zip(
            "demo-app-v0.2.0.zip",
            &[
                ("main.py", b"print('hi')\n", 0o644),
                (
                    "test_main.py",
                    b"def test_ok():\n    assert 1 + 1 == 2\n",
                    0o644,
                ),
            ],
        );
    let zip2 = crate::fixtures::Sandbox::new(&d.path().join("sb2"))
        .unwrap()
        .zip(
            "demo-app-next.zip",
            &[
                ("main.py", b"print('hello')\n", 0o644),
                ("extra.py", b"x = 1\n", 0o644),
                (
                    "test_main.py",
                    b"def test_ok():\n    assert 1 + 1 == 2\n",
                    0o644,
                ),
            ],
        );
    let w = MainWindow::new().unwrap();
    let shell = Rc::new(RefCell::new(Shell::new(App::new(
        Waker::none(),
        paths.clone(),
        Logger::new(None),
        None,
        None,
    ))));
    shell.borrow().regions.attach(&w);
    w.show().unwrap();
    win.set_size(slint::PhysicalSize::new(wd, ht));
    let frame = |n: usize| {
        for _ in 0..n {
            let _ = shell.borrow_mut().frame(&w);
            clock.set(clock.get() + 15);
            slint::platform::update_timers_and_animations();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    };
    let shot = |name: &str| {
        const POINT: u64 = 1_100 * 60;
        clock.set((clock.get() / POINT + 2) * POINT);
        slint::platform::update_timers_and_animations();
        win.request_redraw();
        let mut buf = vec![PremultipliedRgbaColor::default(); (wd * ht) as usize];
        win.draw_if_needed(|r| {
            r.render(&mut buf, wd as usize);
        });
        let bytes: Vec<u8> = buf
            .iter()
            .flat_map(|p| [p.red, p.green, p.blue, 255])
            .collect();
        // (Left out: work partway through, and what's on this computer.)
        const VARIES: [&str; 5] = [
            "03-checking",
            "08-health",
            "09-report",
            "10-settings",
            "13b-building",
        ];
        if !mode.is_empty() && !VARIES.contains(&name) {
            let folder = format!("{wd}x{ht}");
            let update = mode == "update";
            if let Some(c) = crate::still::compare(&folder, name, &bytes, wd, ht, update) {
                changed.borrow_mut().push(c);
            }
        }
        let f = std::fs::File::create(out.join(format!("{name}.png"))).unwrap();
        let mut e = png::Encoder::new(f, wd, ht);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&bytes).unwrap();
    };
    let wait = |what: &str, f: &dyn Fn(&App) -> bool| {
        for _ in 0..1500 {
            frame(1);
            if f(&shell.borrow().app) {
                return;
            }
        }
        panic!("timed out: {what}");
    };
    wait("start-up", &|a| a.env.checked);
    // The first run: tools missing, then nobody signed in, then the code.
    for (name, tools, code) in [
        ("00-setup-tools", false, false),
        ("00-setup-sign-in", true, false),
        ("00-setup-code", true, true),
    ] {
        {
            let a = &mut shell.borrow_mut().app;
            a.tab = Tab::Projects;
            a.env.git = tools;
            a.env.gh = tools;
            a.env.login = None;
            a.env.accounts.clear();
            a.signin.active = code;
            a.signin.code = code.then(|| "1234-ABCD".to_string());
        }
        frame(4);
        shot(name);
    }
    shell.borrow_mut().app.signin = Default::default();
    {
        let mut s = shell.borrow_mut();
        let a = &mut s.app;
        a.env.git = true;
        a.env.gh = true;
        a.env.login = Some("selftest-user".into());
        a.gh = Arc::new(crate::github::FakeGh::new(&d.path().join("gh")));
        a.build_poll = (0, 1);
        a.tab = Tab::Projects;
    }
    frame(3);
    shot("01-empty");
    shell.borrow_mut().app.load_zip(zip.clone());
    frame(3);
    shot("02-stage-loaded");
    shell.borrow_mut().app.stage();
    frame(8);
    shot("03-checking");
    wait("checks", &|a| {
        a.session.checks.is_some() && a.busy.is_none()
    });
    // (Push waits a second after the checks.)
    std::thread::sleep(Duration::from_millis(1100));
    frame(3);
    shot("04-ready");
    // The same project when something's wrong.
    {
        let good = shell.borrow().app.session.checks.clone().unwrap();
        let with = |change: &dyn Fn(&mut Checks)| {
            let mut c = (*good).clone();
            change(&mut c);
            Arc::new(c)
        };
        let failed = with(&|c| {
            c.tests.status = TestStatus::Failed;
            c.tests.summary = "GitHub step \"Run the tests\" failed · Ran 4 of 7 GitHub steps here · 1 failed, 42 passed · jobs: test failed, lint passed".into();
            c.tests.tail = "Passed: [lint] Lint\nFailed: [test] Run the tests\n$ [test] Run the tests\nFAILED test_main.py::test_ok - assert 2 == 3\n1 failed, 42 passed in 1.20s\n".into();
        });
        let secret = with(&|c| c.secrets = vec![a_secret()]);
        let missing = with(&|c| {
            c.tests.status = TestStatus::Failed;
            c.tests.summary = "GitHub step \"Install what the tests need\" failed · Ran 4 of 7 GitHub steps here · jobs: Ubuntu passed, Fedora passed, Arch failed, Debian couldn't run here".into();
            c.tests.tail = "Passed: [Ubuntu] Test\nPassed: [Fedora] Test\nFailed: [Arch] Install what the tests need\n==> Missing dependencies:\n  -> gcc-libs\n==> ERROR: Could not resolve all dependencies.\n".into();
        });
        // Tries before this one, the problems going down.
        for (at, problems) in [("2026-01-05T10:40:00Z", 3), ("2026-01-05T11:08:00Z", 1)] {
            let one = crate::tries::Try {
                at: at.into(),
                tag: Some("v0.2.0".into()),
                problems,
                ..Default::default()
            };
            shell
                .borrow_mut()
                .app
                .tries
                .add(&paths, "demo-app", one)
                .unwrap();
        }
        for (name, c) in [
            ("04b-checks-failed", failed),
            ("04d-package-missing", missing),
            ("04c-secret-found", secret),
        ] {
            shell.borrow_mut().app.session.checks = Some(c);
            frame(5);
            shot(name);
            if name.contains("failed") {
                shell.borrow_mut().app.folds.insert("failed-more");
                frame(4);
                shot("04b-more");
                shell.borrow_mut().app.folds.clear();
            }
        }
        shell.borrow_mut().app.session.checks = Some(good);
        frame(3);
    }
    shell.borrow_mut().app.open_review();
    frame(3);
    shot("05-review");
    shell.borrow_mut().app.session.confirm = false;
    // Other projects in the workspace, one with its details open.
    {
        let a = &mut shell.borrow_mut().app;
        let info = |slug: &str, badge: &str, days: i64, archives| ProjectInfo {
            slug: slug.into(),
            dir: d.path().join("ws").join(slug),
            stack: crate::detect::Stack::Rust,
            badge: badge.into(),
            last_tag: Some("v1.4.0".into()),
            last_push: Some((chrono::Local::now() - chrono::Duration::days(days)).to_rfc3339()),
            archives,
            remote: Some(format!("https://github.com/selftest-user/{slug}.git")),
        };
        a.projects = Arc::new(vec![
            info("cachyplay", "Pushed v1.4.0", 3, 12),
            info("sluice", "Local changes", 9, 4),
            info(
                "a-project-with-quite-a-long-name",
                "Beta v0.6.0-beta.24",
                40,
                1,
            ),
        ]);
        a.expanded_project = Some("sluice".into());
        // (On GitHub, all but the last.)
        for slug in ["cachyplay", "sluice"] {
            ProjectsState::update(&paths, slug, |p| p.keep_without_github = true).unwrap();
        }
    }
    for (tab, name) in [
        (Tab::Projects, "06-projects"),
        (Tab::History, "07-history"),
        (Tab::Health, "08-health"),
        (Tab::Report, "09-report"),
        (Tab::Settings, "10-settings"),
    ] {
        if tab == Tab::Report {
            shell.borrow_mut().app.open_bug_report();
        }
        shell.borrow_mut().app.tab = tab;
        frame(4);
        shot(name);
    }
    shell.borrow_mut().app.tab = Tab::Stage;
    shell.borrow_mut().app.palette = Some(help::Palette::default());
    frame(3);
    shot("11-palette");
    shell.borrow_mut().app.palette = None;
    {
        let mut s = shell.borrow_mut();
        let me = s.app.slot_id;
        s.app.ready = vec![me];
        s.app.session.confirm = false;
        s.app.batch.opened = Some(std::time::Instant::now() - std::time::Duration::from_secs(5));
    }
    frame(4);
    shot("12-ready-popup");
    // Pushed, then the same project again as a release candidate.
    shell.borrow_mut().app.ready.clear();
    shell.borrow_mut().app.push();
    wait("push", &|a| a.session.outcome.is_some() && a.busy.is_none());
    frame(4);
    shot("13-pushed");
    for (tab, name) in [
        (Tab::Projects, "14-projects-pushed"),
        (Tab::History, "15-history-pushed"),
    ] {
        shell.borrow_mut().app.tab = tab;
        frame(4);
        shot(name);
    }
    // A project's own page, opened from the list.
    {
        let a = &mut shell.borrow_mut().app;
        for n in 1..=7 {
            a.history.pushes.push(PushRecord {
                slug: "cachyplay".into(),
                owner: "selftest-user".into(),
                tag: Some(format!("v1.{n}.0")),
                channel: if n == 7 { "beta" } else { "stable" }.into(),
                mode: "update".into(),
                visibility: "public".into(),
                pushed_at: util::now_iso(),
                ..Default::default()
            });
        }
        let dir = d.path().join("ws/cachyplay");
        std::fs::create_dir_all(&dir).unwrap();
        let p = ProjectInfo {
            slug: "cachyplay".into(),
            dir,
            stack: crate::detect::Stack::Rust,
            badge: "Pushed v1.4.0".into(),
            last_tag: Some("v1.7.0".into()),
            last_push: None,
            archives: 0,
            remote: None,
        };
        a.open_project(&p);
    }
    frame(4);
    shot("14b-project-page");
    {
        let a = &mut shell.borrow_mut().app;
        let pushed = a.slot_views()[0].id;
        a.select_slot(pushed);
    }
    // GitHub's build, as it goes and however it ends.
    {
        use crate::github::{Build, BuildProgress, JobProgress};
        shell.borrow_mut().app.tab = Tab::Stage;
        let job = |name: &str, status: &str, conclusion: &str, done, steps| JobProgress {
            name: name.into(),
            status: status.into(),
            conclusion: conclusion.into(),
            done,
            steps,
            current: "cargo test".into(),
        };
        let url = || "https://github.com/me/app/actions/runs/1".to_string();
        let progress = BuildProgress {
            started: Some(chrono::Local::now().timestamp() - 130),
            typical_secs: Some(600),
            jobs: vec![
                job("lint", "completed", "success", 1, 1),
                job("test", "in_progress", "", 3, 9),
                job("arch", "queued", "", 0, 0),
            ],
            typicals: vec![],
        };
        let failed = Build::Failed {
            url: url(),
            step: "test (cargo test)".into(),
            log: "test a ... FAILED\nerror: test failed\nthread 'a' panicked at src/a.rs:1".into(),
        };
        let lost = Build::Lost {
            url: url(),
            why: "GitHub didn't answer".into(),
        };
        for (name, status) in [
            ("13b-building", Build::Running { url: url() }),
            ("13c-build-failed", failed),
            ("13d-build-passed", Build::Passed { url: url() }),
            ("13e-build-cancelled", Build::Cancelled { url: url() }),
            ("13f-build-lost", lost),
        ] {
            {
                let app = &mut shell.borrow_mut().app;
                let w = app.build.as_mut().expect("the build");
                w.id = u64::MAX;
                w.status = Some(status);
                w.progress = Some(progress.clone());
                if name.contains("failed") {
                    // The last word on its jobs, asked for when it failed.
                    let jobs = &mut w.progress.as_mut().unwrap().jobs;
                    jobs[1] = job("test", "completed", "failure", 4, 9);
                    jobs[2] = job("arch", "completed", "success", 3, 3);
                }
                if let Some(o) = app.session.outcome.as_mut() {
                    o.release_failed = name.contains("cancelled").then(|| "HTTP 500".into());
                }
            }
            frame(4);
            shot(name);
            if name == "13c-build-failed" {
                shell.borrow_mut().app.folds.insert("build-more");
                frame(4);
                shot("13c-more");
                shell.borrow_mut().app.folds.clear();
            }
        }
    }
    let rc = d.path().join("demo-app-v1.0.0-rc.1.zip");
    std::fs::copy(&zip2, &rc).unwrap();
    shell.borrow_mut().app.tab = Tab::Stage;
    {
        let app = &mut shell.borrow_mut().app;
        app.load_zip(rc);
        if let Some((id, s)) = app.replace_ask.take() {
            app.replace_slot(id, *s);
            app.zip_placed();
        }
    }
    frame(8);
    shot("16-update-rc");
    shell.borrow_mut().app.session.tag = "v0.3.0-beta.1".into();
    frame(8);
    shot("17-update-beta");
    shell.borrow_mut().app.stage();
    wait("second checks", &|a| {
        a.session.checks.is_some() && a.busy.is_none()
    });
    shell.borrow_mut().app.ready.clear();
    frame(4);
    shot("18-update-ready");
    shell.borrow_mut().app.open_review();
    frame(4);
    shot("19-update-review");
    let changed = changed.into_inner();
    assert!(
        changed.is_empty(),
        "Screens that look different (see /tmp/stowlock-screens/changed-*.png; if that's meant, cargo xtask screens --update):\n{}",
        changed.join("\n")
    );
}

/// Diagnostic: a real check of a three-job project, noting every time
/// something already on screen moves up or down while the checks run.
/// `cargo test --bin stowlock layout_while_checking -- --ignored --nocapture`
#[test]
#[ignore]
fn layout_while_checking() {
    let _one = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |cfg| {
        cfg.rust_update_check = false;
        // The Stage & check button is what's tested (the automatic start has its own test).
        cfg.auto_check = false;
        cfg.install_notice_dismissed = true;
    });
    let wf = b"name: CI\non: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - name: First step\n        run: sleep 2; echo one\n      - name: Second step with a much longer name than the first one has\n        run: sleep 2; echo two\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Check shell scripts (bash -n + shellcheck), Python (pyflakes, ruff format --check) and the version files (scripts/check.sh shell python)\n        run: sleep 2; echo lint\n      - name: Short\n        run: sleep 2; echo s\n  build:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Build it\n        run: sleep 2; echo build\n";
    let zip = crate::fixtures::Sandbox::new(&d.path().join("sb"))
        .unwrap()
        .zip(
            "demo-app-v0.2.0.zip",
            &[
                ("main.py", b"print('hi')\n", 0o644),
                (
                    "test_main.py",
                    b"def test_ok():\n    assert 1 + 1 == 2\n",
                    0o644,
                ),
                (".github/workflows/ci.yml", wf, 0o644),
            ],
        );
    let app = App::new(
        crate::gui::Waker::none(),
        paths.clone(),
        Logger::new(None),
        None,
        None,
    );
    let mut h = Harness::new(app, 1000.0, 760.0);
    wait_until(&mut h, "start-up", |a| a.env.checked);
    sign_in(&mut h, d.path(), "selftest-user");
    h.step();
    h.state_mut().load_zip(zip);
    for _ in 0..3 {
        h.step();
    }
    h.state_mut().stage();
    let snap = |h: &Harness| -> Vec<(String, f32, f32)> {
        h.w.root_element()
            .query_descendants()
            .match_predicate(|e| e.accessible_label().is_some_and(|l| !l.trim().is_empty()))
            .find_all()
            .into_iter()
            .map(|e| {
                (
                    e.accessible_label().unwrap().to_string()
                        + &format!(" @x{:.0}", e.absolute_position().x),
                    e.absolute_position().y,
                    e.size().height,
                )
            })
            .collect()
    };
    assert_eq!(h.state().tab, Tab::Stage, "measuring the wrong page");
    let mut last = snap(&h);
    let mut moves = 0;
    let start = std::time::Instant::now();
    loop {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let now = snap(&h);
        let once =
            |v: &Vec<(String, f32, f32)>, l: &str| v.iter().filter(|(x, _, _)| x == l).count() == 1;
        for (label, y, ht) in &now {
            if !once(&now, label) || !once(&last, label) {
                continue;
            }
            if let Some((_, oy, oh)) = last.iter().find(|(l, _, _)| l == label) {
                if (y - oy).abs() > 0.5 || (ht - oh).abs() > 0.5 {
                    moves += 1;
                    let l: String = label.chars().take(60).collect();
                    println!(
                        "{:>5.1}s  {l:<60}  y {oy:.0}→{y:.0}  h {oh:.0}→{ht:.0}",
                        start.elapsed().as_secs_f32()
                    );
                }
            }
        }
        last = now;
        let done = {
            let a = h.state();
            a.session.checks.is_some() && a.busy.is_none()
        };
        if done || start.elapsed().as_secs() > 120 {
            break;
        }
    }
    println!("moves while checking: {moves}");

    // GitHub's build after a push: jobs appear, steps change, the estimate
    // goes over time.
    {
        let mut a = h.state_mut();
        a.session.outcome = Some(crate::pipeline::PushOutcome {
            tag: Some("v0.2.0".into()),
            ..Default::default()
        });
        a.build = Some(BuildWatch {
            id: 1,
            owner: "selftest-user".into(),
            slug: a.session.slug.clone(),
            tag: Some("v0.2.0".into()),
            commit: "abc".into(),
            status: Some(crate::github::Build::Running {
                url: "https://example.invalid".into(),
            }),
            local_passed: true,
            dismissed: false,
            progress: None,
        });
    }
    h.step();
    h.step();
    let mut last = snap(&h);
    let mut moves = 0;
    let now0 = chrono::Utc::now().timestamp();
    let step_names = [
        "Set up job",
        "The window's font libraries (fontconfig, FreeType)",
        "Run the tests (scripts/check.sh tests; Qt libraries check, then pytest) with a long name that goes on and on",
        "Lint",
    ];
    for f in 0..40u32 {
        {
            let mut a = h.state_mut();
            let b = a.build.as_mut().unwrap();
            if f >= 4 {
                let n_jobs = if f < 12 { 1 } else { 2 };
                let jobs = (0..n_jobs)
                    .map(|j| crate::github::JobProgress {
                        name: if j == 0 {
                            "Checks (Ubuntu)".into()
                        } else {
                            "Arch".into()
                        },
                        status: "in_progress".into(),
                        conclusion: String::new(),
                        done: (f as usize / 6) % 4,
                        steps: 4,
                        current: step_names[(f as usize / 6) % 4].into(),
                    })
                    .collect();
                b.progress = Some(crate::github::BuildProgress {
                    started: Some(now0 - 60 * f as i64),
                    typical_secs: Some(600),
                    jobs,
                    typicals: Vec::new(),
                });
            }
        }
        h.step();
        let now = snap(&h);
        let once =
            |v: &Vec<(String, f32, f32)>, l: &str| v.iter().filter(|(x, _, _)| x == l).count() == 1;
        for (label, y, ht) in &now {
            if !once(&now, label) || !once(&last, label) {
                continue;
            }
            if let Some((_, oy, oh)) = last.iter().find(|(l, _, _)| l == label) {
                if (y - oy).abs() > 0.5 || (ht - oh).abs() > 0.5 {
                    moves += 1;
                    let l: String = label.chars().take(60).collect();
                    println!("frame {f:>2}  {l:<60}  y {oy:.0}→{y:.0}  h {oh:.0}→{ht:.0}");
                }
            }
        }
        last = now;
    }
    println!("moves while GitHub builds: {moves}");
}

/// With "Start the checks when a zip is added" on (the default), a zip is
/// unpacked and checked with no click; off, it waits for Stage & check.
#[test]
fn an_added_zip_starts_its_checks_by_itself() {
    added_zip(true);
}

#[test]
fn an_added_zip_waits_for_the_button_when_asked() {
    added_zip(false);
}

fn added_zip(auto: bool) {
    {
        let _window = one_window();
        let d = tempfile::tempdir().unwrap();
        let paths = test_paths(d.path(), |cfg| {
            assert!(!cfg.auto_check, "off by default");
            cfg.rust_update_check = false;
            cfg.auto_check = auto;
        });
        let zip = crate::fixtures::Sandbox::new(&d.path().join("sb"))
            .unwrap()
            .zip(
                "demo-app-v0.2.0.zip",
                &[("main.py", b"print('hi')\n", 0o644)],
            );
        let mut h = Harness::new(
            App::new(Waker::none(), paths.clone(), Logger::new(None), None, None),
            1180.0,
            820.0,
        );
        wait_until(&mut h, "start-up", |a| a.env.checked);
        sign_in(&mut h, d.path(), "selftest-user");
        h.step();
        h.state_mut().load_zip(zip);
        if auto {
            wait_until(&mut h, "the checks to start by themselves", |a| {
                a.session.stage.is_some() || a.busy.is_some()
            });
            wait_until(&mut h, "the checks to finish", |a| {
                a.session.checks.is_some() && a.busy.is_none()
            });
        } else {
            let t = std::time::Instant::now();
            while t.elapsed() < std::time::Duration::from_millis(1500) {
                h.step();
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let a = h.state();
            assert!(
                a.session.stage.is_none() && a.busy.is_none(),
                "it started without the click"
            );
        }
    }
}

/// A job GitHub runs in a container shows "Run it here" in the results.
#[test]
fn a_container_job_offers_to_run_here() {
    let _window = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |cfg| {
        cfg.rust_update_check = false;
        cfg.auto_check = false;
    });
    let wf = b"on: [push]\njobs:\n  ubuntu:\n    name: Tests (Ubuntu)\n    runs-on: ubuntu-latest\n    steps:\n      - run: true\n  arch:\n    name: Tests (Arch)\n    runs-on: ubuntu-latest\n    container: archlinux:latest\n    steps:\n      - run: true\n";
    let zip = crate::fixtures::Sandbox::new(&d.path().join("sb"))
        .unwrap()
        .zip(
            "demo-app-v0.2.0.zip",
            &[
                ("main.py", b"print('hi')\n", 0o644),
                (".github/workflows/ci.yml", wf, 0o644),
            ],
        );
    let mut h = Harness::new(
        App::new(Waker::none(), paths.clone(), Logger::new(None), None, None),
        1180.0,
        820.0,
    );
    wait_until(&mut h, "start-up", |a| a.env.checked);
    sign_in(&mut h, d.path(), "selftest-user");
    h.step();
    h.state_mut().load_zip(zip);
    h.step();
    h.state_mut().stage();
    wait_until(&mut h, "the checks to finish", |a| {
        a.session.checks.is_some() && a.busy.is_none()
    });
    h.step();
    assert!(
        h.query_all_by_label_contains("Run the container jobs here")
            .next()
            .is_some(),
        "no Run it here button"
    );
}

/// Every page and pop-up, at four window sizes from the smallest the window
/// allows: nothing may need more width than it gets (it would spill over its
/// card or window, or be drawn over its neighbours). The window says so
/// itself while `Fit.check` is on (ui/doc.slint).
#[test]
fn everything_fits_at_every_window_size() {
    use crate::gui::Fit;
    let _window = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |cfg| {
        cfg.rust_update_check = false;
        cfg.install_notice_dismissed = true;
    });
    let sb = crate::fixtures::Sandbox::new(&d.path().join("sb")).unwrap();
    let wf = b"on: [push]\njobs:\n  test:\n    name: Tests (Ubuntu)\n    runs-on: ubuntu-latest\n    steps:\n      - name: Run the tests with a long name that says a lot about what it does (scripts/check.sh tests)\n        run: python3 -m pytest -q || python3 test_main.py\n  arch:\n    name: Tests (Arch)\n    runs-on: ubuntu-latest\n    container: archlinux:latest\n    steps:\n      - run: true\n";
    let good = sb.zip(
        "a-project-with-a-rather-long-name-v0.12.0-beta.17.zip",
        &[
            ("main.py", b"print('hi')\n", 0o644),
            (
                "test_main.py",
                b"def test_ok():\n    assert 1 + 1 == 2\n",
                0o644,
            ),
            (".github/workflows/ci.yml", wf, 0o644),
        ],
    );
    let bad = sb.zip(
        "broken-app-v1.0.0.zip",
        &[
            ("main.py", b"print('hi')\n", 0o644),
            (
                "test_main.py",
                b"def test_the_thing_with_a_long_name_that_fails():\n    assert 1 + 1 == 3, 'expected a much longer message about what went wrong here'\n",
                0o644,
            ),
        ],
    );
    let mut h = Harness::new(
        App::new(Waker::none(), paths.clone(), Logger::new(None), None, None),
        1180.0,
        820.0,
    );
    h.w.global::<Fit>().set_check(true);
    wait_until(&mut h, "start-up", |a| a.env.checked);
    sign_in(&mut h, d.path(), "selftest-user-with-a-long-name");
    {
        let mut a = h.state_mut();
        a.build_poll = (3600, 3600);
    }
    const SIZES: [(f32, f32); 4] = [
        (760.0, 540.0),
        (1000.0, 700.0),
        (1180.0, 820.0),
        (1600.0, 1000.0),
    ];
    let mut problems: Vec<(String, Vec<String>)> = Vec::new();
    // Every line at every size, scrolling through the page.
    let mut check = |h: &mut Harness, what: &str| {
        for (wd, ht) in SIZES {
            h.w.window().set_size(slint::LogicalSize::new(wd, ht));
            for _ in 0..3 {
                h.step();
            }
            // The room the main lines get: the visible page less its margins
            // (28 px each side) and the column beside it (300 + 24 px).
            let aside = if slint::Model::row_count(&h.w.get_aside()) > 0 {
                324.0
            } else {
                0.0
            };
            // From the window's own size: the sidebar (236 px) and the
            // Settings list (214 px) take theirs first.
            let subnav = if slint::Model::row_count(&h.w.get_subnav()) > 0 {
                214.0
            } else {
                0.0
            };
            let page = wd - 236.0 - subnav;
            // With a pop-up open, its lines have their own width (the page
            // behind it is checked in the other states).
            let room = if h.w.get_modal_open() {
                100000.0
            } else {
                page - 56.0 - aside
            };
            h.w.global::<Fit>().set_room(room);
            slint::platform::update_timers_and_animations();
            // Every element looked at first: Slint lays the page out lazily,
            // and its width read before that can be an old one.
            for e in h.w.root_element().query_descendants().find_all() {
                let _ = e.size();
            }
            if h.w.get_page_min_width() > page + 0.5 {
                let key = format!(
                    "the page is cut off on the right  [needs {:.0} px, has {page:.0}]",
                    h.w.get_page_min_width(),
                );
                let at = format!("{what} {wd}×{ht}");
                match problems.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, ats)) => ats.push(at),
                    None => problems.push((key, vec![at])),
                }
            }
            let total = h.w.get_page_content_height();
            let view = h.w.get_page_height().max(100.0);
            let mut y = 0.0;
            loop {
                h.w.set_main_scroll(-y);
                slint::platform::update_timers_and_animations();
                let all: Vec<(String, String, f32, f32)> =
                    h.w.root_element()
                        .query_descendants()
                        .match_predicate(|e| e.accessible_label().is_some_and(|l| !l.is_empty()))
                        .find_all()
                        .into_iter()
                        .map(|e| {
                            (
                                e.accessible_label().unwrap().to_string(),
                                e.accessible_description()
                                    .map(|s| s.to_string())
                                    .unwrap_or_default(),
                                e.absolute_position().x,
                                e.absolute_position().y,
                            )
                        })
                        .collect();
                for (l, desc, x, y0) in &all {
                    if l != "doesn't fit" {
                        continue;
                    }
                    // Name the line by the words in it (within its width).
                    let has: f32 = desc
                        .rsplit("has ")
                        .next()
                        .and_then(|n| n.trim().parse().ok())
                        .unwrap_or(200.0);
                    let words: Vec<&str> = all
                        .iter()
                        .filter(|(l2, _, x2, y2)| {
                            l2 != "doesn't fit"
                                && *y2 >= *y0 - 1.0
                                && *y2 < *y0 + 40.0
                                && *x2 >= *x - 1.0
                                && *x2 < *x + has
                        })
                        .map(|(l2, ..)| l2.as_str())
                        .take(3)
                        .collect();
                    let key = format!("{}  [{desc}]", words.join(" | "));
                    let at = format!("{what} {wd}×{ht}");
                    match problems.iter_mut().find(|(k, _)| *k == key) {
                        Some((_, ats)) => {
                            if !ats.contains(&at) {
                                ats.push(at)
                            }
                        }
                        None => problems.push((key, vec![at])),
                    }
                }
                y += view * 0.8;
                if y > total {
                    break;
                }
            }
            h.w.set_main_scroll(0.0);
        }
        h.w.window()
            .set_size(slint::LogicalSize::new(1180.0, 820.0));
        h.step();
    };
    h.state_mut().tab = Tab::Stage;
    check(&mut h, "Stage, empty");
    h.state_mut().tour_step = Some(0);
    for s in 0..help::TOUR.len() {
        h.state_mut().tour_step = Some(s);
        check(&mut h, &format!("the tour, step {}", s + 1));
    }
    h.state_mut().tour_step = None;
    h.state_mut().load_zip(bad);
    h.step();
    h.state_mut().stage();
    wait_until(&mut h, "the failing checks", |a| {
        a.session.checks.is_some() && a.busy.is_none()
    });
    check(&mut h, "Stage, checks failed");
    h.state_mut().load_zip(good);
    for _ in 0..3 {
        h.step();
    }
    check(&mut h, "Stage, zip added");
    h.state_mut().stage();
    for _ in 0..4 {
        h.step();
    }
    check(&mut h, "Stage, checking");
    wait_until(&mut h, "the checks", |a| {
        a.session.checks.is_some() && a.busy.is_none()
    });
    check(&mut h, "Stage, checks done");
    {
        let mut a = h.state_mut();
        let me = a.slot_id;
        a.ready = vec![me];
        a.session.confirm = false;
    }
    check(&mut h, "the checks-passed pop-up");
    h.state_mut().ready.clear();
    h.state_mut().open_review();
    check(&mut h, "Review");
    h.state_mut().session.confirm = false;
    for (tab, name) in [
        (Tab::Projects, "Projects"),
        (Tab::History, "History"),
        (Tab::Health, "Health"),
        (Tab::Settings, "Settings"),
    ] {
        h.state_mut().tab = tab;
        check(&mut h, name);
    }
    h.state_mut().open_bug_report();
    h.state_mut().tab = Tab::Report;
    check(&mut h, "Report a problem");
    h.state_mut().tab = Tab::Stage;
    h.state_mut().palette = Some(help::Palette::default());
    check(&mut h, "Find anything");
    h.state_mut().palette = None;
    h.state_mut().show_shortcuts = true;
    check(&mut h, "Keyboard shortcuts");
    h.state_mut().show_shortcuts = false;
    h.state_mut().show_uninstall = true;
    check(&mut h, "Uninstall");
    h.state_mut().show_uninstall = false;
    h.step();
    h.state_mut().quit_ask = true;
    check(&mut h, "Quit while busy");
    h.state_mut().quit_ask = false;
    h.step();
    // After a push: each way GitHub's build can go.
    let builds = [
        ("GitHub building", crate::github::Build::Running { url: "https://example.invalid/run/1".into() }),
        ("GitHub passed", crate::github::Build::Passed { url: "https://example.invalid/run/1".into() }),
        (
            "GitHub failed",
            crate::github::Build::Failed {
                url: "https://example.invalid/run/1".into(),
                step: "Tests (Arch) (Open the window and go through every page at three widths)".into(),
                log: "==> Open the window\nCheck failed: with text 1.5x larger, 34 part(s) of the window overlap or don't fit (on: About, Fixes, History, Keyboard shortcuts, Library): OverviewTab › Card › QQuickColumnLayout › QQuickRowLayout spills out".into(),
            },
        ),
        ("GitHub cancelled", crate::github::Build::Cancelled { url: "https://example.invalid/run/1".into() }),
        (
            "GitHub not followed",
            crate::github::Build::Lost {
                url: "https://example.invalid/run/1".into(),
                why: "GitHub kept failing to answer (HTTP 502: Server Error (https://api.github.com/repos/someone/a-project-with-a-rather-long-name/actions/runs))".into(),
            },
        ),
    ];
    for (name, b) in builds {
        {
            let mut a = h.state_mut();
            a.session.outcome = Some(crate::pipeline::PushOutcome {
                tag: Some("v0.12.0-beta.17".into()),
                ..Default::default()
            });
            a.build = Some(BuildWatch {
                id: 99,
                owner: "selftest-user-with-a-long-name".into(),
                slug: a.session.slug.clone(),
                tag: Some("v0.12.0-beta.17".into()),
                commit: "abc".into(),
                status: Some(b),
                local_passed: true,
                dismissed: false,
                progress: None,
            });
        }
        check(&mut h, name);
    }
    let list: Vec<String> = problems
        .iter()
        .map(|(k, ats)| {
            let more = if ats.len() > 3 {
                format!(" (+{} more)", ats.len() - 3)
            } else {
                String::new()
            };
            format!(
                "{k}\n    on: {}{more}",
                ats.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
            )
        })
        .collect();
    assert!(
        problems.is_empty(),
        "{} lines don't fit:\n{}",
        problems.len(),
        list.join("\n")
    );
}

/// Diagnostic: how long one redraw of the app takes (build the screen, bring
/// the window in step), on the Stage page after checks and on Settings.
/// `cargo test --release --bin stowlock frame_cost -- --ignored --nocapture`
#[test]
#[ignore]
fn frame_cost() {
    let _one = one_window();
    let d = tempfile::tempdir().unwrap();
    let paths = test_paths(d.path(), |cfg| {
        cfg.rust_update_check = false;
    });
    let zip = crate::fixtures::Sandbox::new(&d.path().join("sb"))
        .unwrap()
        .zip(
            "demo-app-v0.2.0.zip",
            &[
                ("main.py", b"print('hi')\n", 0o644),
                ("test_main.py", b"def test_ok():\n    assert True\n", 0o644),
            ],
        );
    let mut h = Harness::new(
        App::new(Waker::none(), paths.clone(), Logger::new(None), None, None),
        1180.0,
        820.0,
    );
    wait_until(&mut h, "start-up", |a| a.env.checked);
    h.state_mut().tab = Tab::Stage;
    h.state_mut().load_zip(zip);
    h.step();
    h.state_mut().stage();
    wait_until(&mut h, "checks", |a| {
        a.session.checks.is_some() && a.busy.is_none()
    });
    for (tab, name) in [
        (Tab::Stage, "Stage"),
        (Tab::Settings, "Settings"),
        (Tab::History, "History"),
    ] {
        h.state_mut().tab = tab;
        h.step();
        let t = std::time::Instant::now();
        for _ in 0..100 {
            h.step();
        }
        println!(
            "{name}: {:.2} ms a redraw",
            t.elapsed().as_secs_f64() * 10.0
        );
    }
}
