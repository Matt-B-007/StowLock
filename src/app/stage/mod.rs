// SPDX-License-Identifier: GPL-3.0-or-later
//! The App's stage code (part of the StowLock window).
use super::*;

mod checking;
mod ready;
mod results;
mod route;

pub(super) use results::container_only_jobs;

/// The Ready card's one line: "3 jobs passed · 2,263 tests · no secrets ·
/// 4 min 48 s".
pub(super) fn ready_headline(summary: &str, jobs: usize, no_secrets: bool, ms: u128) -> String {
    let mut parts: Vec<String> = Vec::new();
    match jobs {
        0 => {}
        n => parts.push(format!("{} passed", util::count(n, "job"))),
    }
    // The last "N passed" (or "N tests passed") in the summary.
    let re = crate::re!(r"(\d+) (?:tests? )?passed");
    if let Some(n) = re
        .captures_iter(summary)
        .last()
        .and_then(|c| c[1].parse().ok())
    {
        parts.push(util::count(n, "test"));
    }
    if no_secrets {
        parts.push("no secrets".into());
    }
    parts.push(crate::clock::took(ms));
    parts.join(" · ")
}

#[cfg(test)]
mod headline_tests {
    #[test]
    fn the_ready_line_is_short() {
        let s = "Passed: Ran 8 of 11 GitHub steps here · 3 steps only for GitHub's machine · 3436 passed, 19 skipped · jobs: test passed, rust passed, lint passed";
        assert_eq!(
            super::ready_headline(s, 3, true, 403_000),
            "3 jobs passed · 3,436 tests · no secrets · 6 min 43 s"
        );
        assert_eq!(
            super::ready_headline("Passed: 1 test passed", 1, false, 900),
            "1 job passed · 1 test · 900 ms"
        );
    }
}

impl App {
    pub(super) fn banners(&mut self, d: &mut Doc) {
        self.downloads_banner(d);
        // Setup and install reminders belong to Stage, where work starts;
        // Settings has its own account panel. Updates and crashes show anywhere.
        let home = self.tab == Tab::Stage;
        if home && self.env.checked && !self.env.ready() && !self.setting_up() {
            let what = if !self.env.git || !self.env.gh {
                "Git and GitHub's gh tool need to be installed."
            } else {
                "Sign in to GitHub to push projects."
            };
            let mut go = false;
            d.banner(doc::WARNING, |d| {
                d.row(|r| {
                    r.text(t(format!("Finish setup: {what}")).tone(doc::WARNING));
                    go = r.button("Finish setup");
                });
            });
            if go {
                self.open_account_settings();
            }
        }
        if self.env.offline {
            d.text(muted("Offline: using local projects only.").small());
        }
        if home && self.env.secure() == Some(false) {
            let mut go = false;
            d.banner(doc::WARNING, |d| {
                d.row(|r| {
                    r.text("Your GitHub sign-in is stored in a plain file instead of the system keyring.");
                    go = r.button("Move to secure storage");
                });
            });
            if go {
                self.tab = Tab::Settings;
                self.start_sign_in();
            }
        }
        let mut dismiss_update = false;
        let mut do_update: Option<String> = None;
        let mut restart: Option<PathBuf> = None;
        let mut wait_restart: Option<PathBuf> = None;
        let notes_open = self.folds.contains("whats-new");
        let mut toggle_notes = false;
        match &self.update {
            UpdateState::None => {}
            UpdateState::Available(rel) => {
                let aur = self.pacman_pkg.clone();
                d.banner(doc::ACCENT, |d| {
                    d.row(|r| {
                        r.text(format!(
                            "StowLock {} is available (you have {APP_VERSION}).",
                            rel.label()
                        ));
                        if let Some(pkg) = &aur {
                            r.text(format!(
                                "Update it with your AUR helper ({pkg}), for example: paru -Syu"
                            ));
                        }
                        r.fill();
                        if aur.is_none() && r.primary(&format!("Update to {}", rel.label()), true) {
                            do_update = Some(rel.tag.clone());
                        }
                        dismiss_update =
                            r.add(B::link("").icon(ui::icon::X).name("Dismiss").tip("Dismiss"));
                    });
                    if !rel.notes.is_empty() {
                        toggle_notes = d.fold("What's new", "", notes_open);
                        if notes_open {
                            d.text(rel.notes.as_str());
                        }
                    }
                });
            }
            UpdateState::Working(tag) => {
                let tag = tag.clone();
                self.repaint_after(Duration::from_millis(250));
                d.banner(doc::ACCENT, |d| update_progress(d, &tag));
            }
            UpdateState::Ready(tag, p) => {
                // Restarting stops checks and pushes: with work running, it
                // waits for it (or stops it, if you say so).
                let work = self.work_running();
                let waiting = self.restart_when_idle.is_some();
                d.banner(doc::SUCCESS, |d| {
                    d.row(|r| {
                        if work.is_empty() {
                            r.text(format!("StowLock {tag} is installed."));
                            r.fill();
                            if r.primary("Restart now", true) {
                                restart = Some(p.clone());
                            }
                        } else if waiting {
                            r.text(format!(
                                "StowLock {tag} is installed. It restarts by itself when {} finishes.",
                                work.join(", ")
                            ));
                            r.fill();
                            if r.button(&format!("Restart now (stops {})", work.join(", "))) {
                                restart = Some(p.clone());
                            }
                        } else {
                            r.text(format!(
                                "StowLock {tag} is installed. Restarting now would stop {}.",
                                work.join(", ")
                            ));
                            r.fill();
                            if r.primary("Restart when it's done", true) {
                                wait_restart = Some(p.clone());
                            }
                            if r.button(&format!("Restart now (stops {})", work.join(", "))) {
                                restart = Some(p.clone());
                            }
                        }
                    });
                });
                if waiting && work.is_empty() {
                    restart = self.restart_when_idle.take();
                }
            }
            UpdateState::Failed(e) => {
                let e = e.clone();
                d.banner(doc::WARNING, |d| {
                    d.row(|r| {
                        r.text(format!(
                            "The update didn't install: {}. Your current version keeps working.",
                            e.lines().next().unwrap_or("")
                        ));
                        r.fill();
                        dismiss_update =
                            r.add(B::link("").icon(ui::icon::X).name("Dismiss").tip("Dismiss"));
                    });
                });
            }
        }
        if toggle_notes {
            if notes_open {
                self.folds.remove("whats-new");
            } else {
                self.folds.insert("whats-new");
            }
        }
        if let Some(p) = wait_restart {
            self.restart_when_idle = Some(p);
        }
        if dismiss_update {
            self.update = UpdateState::None;
        }
        if let Some(tag) = do_update {
            self.apply_update(tag);
        }
        if let Some(p) = restart {
            // A clean exit: save settings and clear the "running" mark first,
            // so the new version doesn't think this one closed unexpectedly.
            self.save_config();
            report::mark_stopped(&self.paths);
            if updater::restart(&p).is_ok() {
                std::process::exit(0);
            }
            // The new version didn't start: this one keeps running.
            let _ = report::mark_running(&self.paths);
        }
        if let Some(prev) = self.rollback_offer.clone() {
            let (mut go_back, mut dismiss) = (false, false);
            d.banner(doc::ERROR, |d| {
                d.row(|r| {
                    r.text(format!(
                        "StowLock {APP_VERSION} closed unexpectedly last time. Go back to {prev}?"
                    ));
                    r.fill();
                    go_back = r.primary(&format!("Go back to {prev}"), true);
                    dismiss = r.add(B::link("").icon(ui::icon::X).name("Dismiss").tip("Dismiss"));
                });
            });
            if dismiss {
                self.rollback_offer = None;
            }
            if go_back {
                self.start_rollback();
            }
        }
        if let Some(p) = self.crash_report.clone() {
            let (mut report, mut view, mut dismiss) = (false, false, false);
            d.banner(doc::ERROR, |d| {
                d.row(|r| {
                    r.text("StowLock closed unexpectedly last time.");
                    r.fill();
                    report = r.button_icon(ui::icon::BUG, "Report");
                    view = r.button("View the crash report");
                    dismiss = r.button("Dismiss");
                });
            });
            if report {
                self.tab = Tab::Report;
            }
            if view {
                let _ = proc::xdg_open(&p.display().to_string());
            }
            if dismiss {
                self.crash_report = None;
            }
        }
        // The install notice shows on the empty Stage only, until it's
        // dismissed for good; Settings › About keeps the Install button.
        if home
            && !self.installed
            && !self.config.install_notice_dismissed
            && self.slot_count() == 0
        {
            let older_installed = self
                .installed_version
                .clone()
                .filter(|v| instance::is_older(v, APP_VERSION));
            let newer_installed = self
                .installed_version
                .clone()
                .filter(|v| instance::is_older(APP_VERSION, v));
            let (mut do_install, mut dismiss) = (false, false);
            d.banner(doc::ACCENT, |d| {
                d.row(|r| {
                    if let Some(v) = &newer_installed {
                        r.text(format!(
                            "This is an older copy ({APP_VERSION}). The installed StowLock is {v}: open StowLock from your app menu to use it."
                        ));
                        r.fill();
                    } else if let Some(v) = &older_installed {
                        r.text(format!(
                            "The installed StowLock is older ({v}). This copy is {APP_VERSION}."
                        ));
                        r.fill();
                        do_install = r.button("Replace the installed version");
                    } else {
                        r.text("StowLock isn't installed yet, so it won't appear in your app menu.");
                        r.fill();
                        do_install = r.button("Install StowLock");
                    }
                    dismiss = r.add(B::link("").icon(ui::icon::X).name("Dismiss").tip("Dismiss"));
                });
            });
            if dismiss {
                self.installed = true;
                self.config.install_notice_dismissed = true;
            }
            if do_install {
                self.install_self();
            }
        }
    }

    /// Install (or replace) the installed copy with this one.
    pub(super) fn install_self(&mut self) {
        match install::install(&self.install_inst) {
            Ok(r) => {
                for l in r.lines.iter().chain(r.warnings.iter()) {
                    self.log.info("install", l);
                }
                self.toast(
                    &r.lines
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "Installed.".into()),
                );
                self.installed = true;
                self.really_installed = true;
            }
            Err(e) => self.fail(&e, "install"),
        }
    }

    pub(super) fn error_card(&mut self, d: &mut Doc) {
        let Some((f, raw)) = self.error.clone() else {
            return;
        };
        let details_open = self.folds.contains("error-details");
        let (mut sign_in, mut identity, mut switch, mut bug, mut dismiss, mut toggle) =
            (false, false, false, false, false, false);
        d.banner(doc::ERROR, |d| {
            d.text(t(&f.message).tone(doc::ERROR).strong());
            d.row(|r| {
                match f.action {
                    Some(Action::SignIn) => sign_in = r.button("Sign in"),
                    Some(Action::SetIdentity) => identity = r.button("Set name and email"),
                    Some(Action::SwitchToUpdate) => switch = r.button("Switch to Update"),
                    Some(Action::Retry) | Some(Action::BugReport) | None => {}
                }
                bug = r.button("Bug report");
                dismiss = r.button("Dismiss");
            });
            toggle = d.fold("Details", "", details_open);
            if details_open {
                d.code(&crate::secrets::redact_secrets(&raw), "Error details");
            }
        });
        if toggle {
            if details_open {
                self.folds.remove("error-details");
            } else {
                self.folds.insert("error-details");
            }
        }
        if sign_in {
            self.tab = Tab::Settings;
            self.start_sign_in();
        }
        if identity {
            self.tab = Tab::Settings;
        }
        if switch {
            self.session.mode = Mode::Update;
            self.error = None;
        }
        if bug {
            self.open_bug_report();
        }
        if dismiss {
            self.error = None;
        }
    }

    pub(super) fn stage_tab(&mut self, d: &mut Doc, hovering: bool) {
        self.error_card(d);
        self.rust_notice(d);
        let has_zip = slots::has_project(&self.session);
        let mut pick = false;
        let mut use_newer: Option<PathBuf> = None;
        if self.setting_up() {
            self.setup_page(d);
            return;
        }
        if !has_zip {
            // Other projects in the list: show them first, then the drop area.
            if self.busy.is_none() && self.slot_count() > 0 {
                self.overview_screen(d);
                d.space(12.0);
            }
            self.welcome(d, hovering);
            // The log drawer waits until there's a project (or you open it
            // with Ctrl+L).
            if self.show_log {
                self.log_drawer(d);
            }
            return;
        }
        if self.session.resumed {
            self.resumed_build(d);
            return;
        }
        // ---- the project and where it is in the flow
        let mut remove_me = false;
        let title = if self.session.slug.is_empty() {
            "New project".to_string()
        } else {
            self.session.slug.clone()
        };
        let idle = self.busy.is_none() && self.session.queued.is_none();
        let listed = self.slot_count() > 1 || self.session.outcome.is_some();
        // (The bottom bar has it once a push has gone well.)
        let can_add = self.next_step() != next_step::Next::AddZip;
        d.title_with(&title, "", |r| {
            if listed {
                remove_me = r.add(
                    B::button("Remove from list")
                        .enabled(idle)
                        .tip("Takes this project off the list. Nothing is deleted."),
                );
            }
            // Another zip is a new row; this one carries on.
            if can_add {
                pick |= r.button_icon(ui::icon::PLUS, "Add another zip…");
            }
        });
        let tag = self.session.tag.trim().to_string();
        let pushed = self
            .session
            .outcome
            .as_ref()
            .is_some_and(|o| !o.nothing_to_push);
        let archive_only = self.session.archive_only;
        let new_repo = self.session.mode == Mode::New;
        let channel = self.session.channel;
        d.row(|r| {
            if !tag.is_empty() {
                r.text(t(&tag).mono());
            }
            if archive_only {
                r.pill("ARCHIVE ONLY", doc::MUTED, true);
                r.help(
                    "The zip is filed with the project. Nothing is unpacked, checked or pushed.",
                );
            } else {
                if pushed {
                    r.pill("PUSHED", doc::SUCCESS, false);
                } else {
                    r.pill(
                        if new_repo { "NEW REPO" } else { "UPDATE" },
                        doc::ACCENT,
                        false,
                    );
                }
                r.pill(
                    if tag.is_empty() {
                        "NO RELEASE"
                    } else {
                        version::badge(&tag, channel)
                    },
                    doc::MUTED,
                    false,
                );
            }
            r.fill();
        });
        let (zip_line, hover) = if let Some(z) = &self.session.zip {
            let name = z
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let about = self
                .session
                .zip_info
                .as_ref()
                .map(|i| format!(" · {}", i.describe()))
                .unwrap_or_default();
            (format!("{name}{about}"), util::tilde(z))
        } else if let Some(st) = &self.session.stage {
            (
                format!("{} · loaded from your workspace", util::tilde(&st.dir)),
                util::tilde(&st.dir),
            )
        } else {
            (String::new(), String::new())
        };
        let mut line = zip_line;
        if let Some(st) = &self.session.stage {
            line.push_str(&format!(
                " · {} · {} · {}",
                st.stack().name(),
                util::count(st.files, "file"),
                util::human_size(st.size)
            ));
        }
        d.text(muted(line).small().elide().tip(hover));
        d.space(6.0);
        let flow: Vec<(&str, &str)> = self
            .flow()
            .into_iter()
            .map(|(n, f)| (n, f.state()))
            .collect();
        d.steps(&flow);
        d.space(4.0);
        // Finished: it leaves the list in a minute, unless you keep it.
        if let Some(secs) = self.leaves_in(self.slot_id) {
            let mut keep = false;
            d.banner(doc::SUCCESS, |d| {
                d.row(|r| {
                    r.icon(ui::icon::CHECK, doc::SUCCESS);
                    r.text(
                        t(format!(
                            "Done. Leaving the list in {}",
                            after_push::clock(secs)
                        ))
                        .tone(doc::SUCCESS),
                    );
                    r.fill();
                    keep = r.small("Keep it here");
                });
            });
            self.repaint_after(Duration::from_secs(1));
            if keep {
                self.keep_done.insert(self.slot_id);
            }
            d.space(4.0);
        }
        // Make sure it's the zip you meant.
        if self.session.stage.is_none() {
            if let Some(newer) = self.session.newer_copy.clone() {
                d.banner(doc::WARNING, |d| {
                    d.text(format!(
                        "There's a newer copy of this download beside it: {}",
                        newer
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    ));
                    d.row(|r| {
                        if r.button_icon(ui::icon::PACKAGE, "Use the newer copy") {
                            use_newer = Some(newer.clone());
                        }
                    });
                });
            } else if self.session.same_zip {
                d.banner(doc::WARNING, |d| {
                    d.text("This is the same zip as last time (identical contents). If you downloaded a fixed one, choose it instead.");
                });
            }
        }
        if pick {
            self.pick_zip();
        }
        if remove_me {
            let id = self.slot_id;
            self.remove_slot(id);
            return;
        }
        if let Some(z) = use_newer {
            // The newer copy takes this one's place (not a new row).
            if self.busy.is_none() {
                self.session = Session::new(&self.config);
            }
            self.load_zip(z);
        }
        // Reviewing: the whole push on one page, in place of the work.
        if self.session.confirm && self.session.stage.is_some() {
            self.review_page(d);
            self.log_drawer(d);
            return;
        }
        self.stage_body(d);
        self.log_drawer(d);
    }

    /// Stage's side column: this release (beside the work when there's room).
    pub(super) fn stage_aside(&mut self, d: &mut Doc) {
        let has_zip = slots::has_project(&self.session);
        if !has_zip
            || self.session.resumed
            || (self.session.confirm && self.session.stage.is_some())
        {
            return;
        }
        self.release_panel(d);
    }

    /// Where the project is in the flow, for the steps along the top.
    pub(super) fn flow(&self) -> Vec<(&'static str, ui::Flow)> {
        use ui::Flow::*;
        let s = &self.session;
        let staged = s.stage.is_some();
        let checks = s.checks.as_ref().map(|c| c.tests.status);
        let pushed = s.outcome.is_some();
        let partial = s.checks.as_ref().is_some_and(|c| c.partial);
        let check = match (&checks, staged, pushed) {
            (_, _, true) => Done,
            (_, false, _) => Todo,
            (None, true, _) => Active,
            (Some(TestStatus::Failed), _, _) => Failed,
            (Some(TestStatus::Cancelled), _, _) => Stopped,
            (Some(TestStatus::Skipped), _, _) => Skipped,
            (Some(TestStatus::Passed), _, _) if partial => Active,
            // Something secret-looking stops it here.
            (Some(TestStatus::Passed), _, _) if self.secret_stops_push() => Failed,
            (Some(TestStatus::Passed), _, _) => Done,
        };
        // After the checks, reviewing is what's next.
        let review = if pushed {
            Done
        } else if s.confirm || matches!(check, Done | Skipped) {
            Active
        } else {
            Todo
        };
        let build = match self.build.as_ref().filter(|w| !w.dismissed && pushed) {
            // Closing its card doesn't make it pass.
            None if self.build_failed() => Failed,
            Some(w) => match &w.status {
                Some(crate::github::Build::Passed { .. }) => Done,
                Some(crate::github::Build::Failed { .. }) => Failed,
                // Nothing for GitHub to build.
                Some(crate::github::Build::None) => Done,
                Some(crate::github::Build::Cancelled { .. })
                | Some(crate::github::Build::Lost { .. }) => Skipped,
                _ => Active,
            },
            None if pushed => Done,
            None => Todo,
        };
        if s.archive_only {
            return vec![
                ("Zip", Done),
                ("Where it goes", if pushed { Done } else { Active }),
                ("Archive", if pushed { Done } else { Todo }),
            ];
        }
        // The same five from start to finish, whatever turns out to be in
        // the project.
        vec![
            ("Zip", Done),
            ("Where it goes", if staged { Done } else { Active }),
            ("Check", check),
            ("Review", review),
            ("GitHub", build),
        ]
    }

    /// The first run: git, gh and a GitHub sign-in are still missing, and
    /// there's no project yet.
    pub(super) fn setting_up(&self) -> bool {
        self.env.checked
            && !self.env.ready()
            && !self.folds.contains("setup-later")
            && self.slot_count() == 0
            && !slots::has_project(&self.session)
    }

    /// One thing to do: sign in (or install what that needs).
    fn setup_page(&mut self, d: &mut Doc) {
        d.title(
            "Welcome to StowLock",
            "It turns a project zip into a tested GitHub release, with your own GitHub account.",
        );
        d.space(8.0);
        let mut later = false;
        d.card(|d| {
            d.space(6.0);
            d.picture("lock", 96, "StowLock's lock");
            let tools = self.env.git && self.env.gh;
            d.text(
                t(if tools {
                    "Sign in to GitHub"
                } else {
                    "First, two small tools"
                })
                .heading()
                .center(),
            );
            d.text(
                muted(if tools {
                    "Your browser opens with a one-time code, already copied. Paste it, approve, and come back here."
                } else {
                    "StowLock uses git and GitHub's own gh. Then you sign in."
                })
                .center(),
            );
            d.space(4.0);
            if self.tools_step(d) {
                self.sign_in_step(d);
                if !self.signin.active {
                    let mut go = false;
                    d.row(|r| {
                        r.fill();
                        go = r.add(B::primary("Sign in with GitHub").glow(true));
                        r.fill();
                    });
                    if go {
                        self.start_sign_in();
                    }
                }
            }
            d.space(4.0);
            // (While signing in, Cancel is the way out.)
            if !self.signin.active {
            d.row(|r| {
                r.fill();
                later = r.add(
                    B::link("Not now").tip("Look around and check projects. Pushing needs a sign-in."),
                );
                r.fill();
            });
            }
            d.text(
                muted("GitHub's own tool signs you in: StowLock never sees your password.")
                    .small()
                    .center(),
            );
            d.space(6.0);
        });
        if later {
            self.folds.insert("setup-later");
        }
    }

    /// No zip yet: a big place to drop one, and your projects to pick up again.
    fn welcome(&mut self, d: &mut Doc, hovering: bool) {
        d.title("Stage", "Turn a project zip into a tested GitHub release.");
        d.space(8.0);
        let mut pick = false;
        let idle = self.busy.is_none();
        let more = self.folds.contains("more-ways");
        let mut toggle = false;
        let watch = self.config.watch_downloads;
        d.card_active(hovering, |d| {
            d.space(6.0);
            d.picture("hero", 360, "A zip parcel beside StowLock's lock");
            d.text(
                t(if hovering {
                    "Drop the zip to load it"
                } else {
                    "Drop a project zip anywhere in this window"
                })
                .heading()
                .center(),
            );
            d.space(6.0);
            d.row(|r| {
                r.fill();
                pick |= r.add(
                    B::primary("Choose a .zip…  Ctrl+O")
                        .enabled(idle)
                        .glow(true),
                );
                r.fill();
            });
            d.space(4.0);
            // Other ways in, for when dragging isn't handy: behind a link.
            d.row(|r| {
                r.fill();
                toggle = r.link(if more {
                    "Fewer details"
                } else {
                    "More ways to add a zip"
                });
                r.fill();
            });
            if more {
                for line in [
                    Some("Copy a zip in your file manager and press Ctrl+V here."),
                    Some("In Dolphin, right-click it › Open With › StowLock."),
                    watch.then_some("New zips in your Downloads folder are offered at the top."),
                ]
                .into_iter()
                .flatten()
                {
                    d.text(muted(line).small().center());
                }
            }
            d.space(6.0);
        });
        if toggle {
            if more {
                self.folds.remove("more-ways");
            } else {
                self.folds.insert("more-ways");
            }
        }
        if pick {
            self.pick_zip();
        }
        // Your projects, newest push first: pick one up again from its folder.
        let mut newest: Vec<&ProjectInfo> = self.projects.iter().collect();
        newest.sort_by(|a, b| b.last_push.cmp(&a.last_push));
        let recent: Vec<ProjectInfo> = newest.into_iter().take(5).cloned().collect();
        if !recent.is_empty() {
            d.space(12.0);
            let mut open: Option<ProjectInfo> = None;
            d.card(|d| {
                d.heading("Your projects");
                for p in &recent {
                    d.row(|r| {
                        r.text(t(&p.slug).strong());
                        if let Some(tag) = &p.last_tag {
                            r.text(t(tag).mono().small().muted());
                        }
                        r.fill();
                        if let Some(when) = &p.last_push {
                            r.text(muted(format!("pushed {}", crate::clock::iso(when))).small());
                        }
                        if r.add(
                            B::small("Open")
                                .name(format!("Open {}", p.slug))
                                .tip("Load it from its folder to check and push again"),
                        ) {
                            open = Some(p.clone());
                        }
                    });
                }
            });
            if let Some(p) = open {
                self.load_project(&p);
            }
        }
    }

    /// The work for the current step.
    fn stage_body(&mut self, d: &mut Doc) {
        d.space(8.0);
        // Where it goes is at the top, whatever happens below it.
        let pushed = self.session.outcome.is_some();
        let staged = self.session.stage.is_some();
        if pushed {
            self.session.edit_route = false;
        }
        let editing = staged && self.session.edit_route && !self.session.archive_only;
        if staged && !self.session.archive_only {
            // Once staged, the route is done: one line, and a way back to it.
            let mut toggle = false;
            let to = if self.session.owner.is_empty() {
                self.session.slug.clone()
            } else {
                format!("github.com/{}/{}", self.session.owner, self.session.slug)
            };
            // (As tall without its link as with it.)
            let pad = if pushed { 4.0 } else { 0.0 };
            d.space(pad);
            d.row(|r| {
                r.text(muted("Goes to").small());
                r.text(t(to).mono().small().elide());
                if !pushed {
                    toggle = r.add(if editing {
                        B::link("Done editing")
                    } else {
                        B::link("Edit").name("Edit route and details")
                    });
                }
                r.fill();
            });
            if toggle {
                self.session.edit_route = !editing;
            }
            d.space(6.0 + pad);
        }
        if !staged || editing || self.session.archive_only {
            self.routing_card(d);
            d.space(8.0);
        }
        if (!staged || editing) && !self.session.archive_only {
            self.details_card(d);
            d.space(8.0);
        }
        if self.checks_passed() && !self.session.archive_only {
            self.ready_card(d);
        }
        // Jobs left to GitHub's containers: offered where it's seen (the
        // results themselves are folded away once the checks pass).
        if self.session.outcome.is_none() && self.busy.is_none() && !self.session.archive_only {
            if let Some(c) = self.session.checks.clone() {
                self.container_offer(d, &c, true);
            }
        }
        // Pushed: what GitHub is doing with it comes first.
        if let Some(out) = self.session.outcome.clone() {
            // (What needs you is above what went well.)
            if self.build_failed() || self.release_unfinished() {
                self.after_push_cards(d);
                self.completion_card(d, &out);
                d.space(8.0);
            } else {
                self.completion_card(d, &out);
                d.space(8.0);
                self.after_push_cards(d);
            }
        }
        if !self.session.archive_only {
            self.results_card(d);
        } else {
            let note = match (
                &self.session.found_version,
                self.session.tag_auto,
                self.session.tag.trim().is_empty(),
            ) {
                (Some(v), true, false) => format!("Found {} in {}.", v.tag, v.source),
                (_, _, true) => "No version found; the date and time will be used.".to_string(),
                _ => "Using the version you typed.".to_string(),
            };
            let archived = {
                let tag = self.session.tag.trim().to_string();
                (!tag.is_empty()
                    && crate::archive::already_archived(
                        &self.config.archive_root(),
                        &self.session.slug,
                        &tag,
                    ))
                .then_some(tag)
            };
            let note_seen = self.archive_note_seen;
            let sess = &mut self.session;
            d.card(|d| {
                d.heading("Archive only");
                d.text("The zip is filed with this project. Nothing is extracted, checked or pushed to GitHub.");
                d.space(4.0);
                d.setting("Version", &note, |r| {
                    if r.input_width("Version", &mut sess.tag, "optional", 140).changed {
                        sess.tag_auto = false;
                    }
                });
                if let Some(tag) = &archived {
                    d.text(t(format!("{tag} is already archived for this project. The new copy is kept alongside it (nothing is overwritten).")).tone(doc::WARNING).small());
                }
                d.space(4.0);
                d.row(|r| {
                    if r.radio(sess.archive_move, "Move (clears Downloads)") {
                        sess.archive_move = true;
                    }
                    if r.radio(!sess.archive_move, "Copy") {
                        sess.archive_move = false;
                    }
                });
                if !note_seen {
                    d.text(muted("Archived zips are kept exactly as downloaded, including any .env files.").small());
                }
            });
        }
    }
}

/// Is this hint something to paste into a terminal (rather than a sentence)?
pub(super) fn is_command(hint: &str) -> bool {
    const STARTS: [&str; 16] = [
        "sudo ", "pacman ", "paru ", "yay ", "pip ", "pip3 ", "pipx ", "python ", "python3 ",
        "cargo ", "rustup ", "npm ", "pnpm ", "yarn ", "go ", "bash ",
    ];
    let h = hint.trim();
    !h.contains('\n') && STARTS.iter().any(|s| h.starts_with(s))
}

/// How far through the whole update it is, from 0 to 1. Each step gets the
/// share of the bar it takes in time: the download nearly all of it.
pub(super) fn update_overall(step: u8, download: Option<f32>) -> f32 {
    // Where each step starts; the download fills 0 to 0.8.
    const START: [f32; 5] = [0.0, 0.80, 0.85, 0.95, 1.0];
    let step = step.clamp(1, 4) as usize;
    let within = if step == 1 {
        download.unwrap_or(0.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    START[step - 1] + (START[step] - START[step - 1]) * within
}

/// The update's progress: one bar for the whole update, and one line under
/// it with the same percent, what's happening and (while downloading) the
/// size and time left. Nothing is drawn on top of the bar.
fn update_progress(d: &mut Doc, tag: &str) {
    let p = crate::updater::progress();
    let step = p.as_ref().map(|p| p.step).unwrap_or(1).clamp(1, 4);
    let name = crate::updater::STEPS[(step - 1) as usize];
    d.row(|r| {
        r.spinner();
        r.text(t(format!("Updating to StowLock {tag}")).strong());
    });
    let download = p.as_ref().and_then(|p| p.fraction());
    let overall = update_overall(step, download);
    d.row(|r| r.progress(overall, 420));
    let mb = |b: u64| b as f64 / 1_048_576.0;
    let mut line = format!("{name} · {:.0}%", overall * 100.0);
    if let (1, Some(p)) = (step, &p) {
        match (p.fraction(), p.total) {
            (Some(_), Some(total)) => {
                line.push_str(&format!(" · {:.1} of {:.1} MB", mb(p.done), mb(total)));
                line.push_str(&match p.secs_left() {
                    Some(s) if s >= 60 => format!(" · about {} min {} s left", s / 60, s % 60),
                    Some(s) => format!(" · about {s} s left"),
                    None => " · working out the time left".to_string(),
                });
            }
            _ => line.push_str(&format!(" · {:.1} MB so far", mb(p.done))),
        }
    }
    d.text(muted(line).small());
}

impl App {
    /// A GitHub build followed again after StowLock restarted: there's no
    /// zip or checks for it here, just the build.
    fn resumed_build(&mut self, d: &mut Doc) {
        let title = self.session.slug.clone();
        let mut remove = false;
        d.title_with(
            &title,
            "Pushed before StowLock was last closed. StowLock is following GitHub's build again.",
            |r| {
                remove = r.button("Remove from list");
            },
        );
        let tag = self.session.tag.trim().to_string();
        d.row(|r| {
            if !tag.is_empty() {
                r.text(t(&tag).mono());
            }
            r.pill("PUSHED", doc::SUCCESS, false);
            r.fill();
        });
        d.space(8.0);
        self.after_push_cards(d);
        if remove {
            let id = self.slot_id;
            self.remove_slot(id);
        }
    }
}

#[cfg(test)]
mod update_bar_tests {
    use super::update_overall;

    #[test]
    fn the_bar_and_the_percent_cover_the_whole_update() {
        assert_eq!(update_overall(1, Some(0.0)), 0.0);
        assert!((update_overall(1, Some(0.5)) - 0.4).abs() < 1e-6);
        // The end of the download is most of the way, not a quarter.
        assert!((update_overall(1, Some(1.0)) - 0.8).abs() < 1e-6);
        assert!((update_overall(2, None) - 0.8).abs() < 1e-6);
        assert!(update_overall(3, None) > update_overall(2, None));
        assert!(update_overall(4, None) > update_overall(3, None));
        assert!(update_overall(4, None) < 1.0);
        // Never backwards from one step to the next.
        let mut last = 0.0;
        for step in 1..=4u8 {
            for f in [0.0, 0.5, 1.0] {
                let v = update_overall(step, Some(f));
                assert!(v + 1e-6 >= last, "step {step} at {f}");
                last = v;
            }
        }
    }
}
