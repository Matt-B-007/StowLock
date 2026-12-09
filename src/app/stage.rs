// SPDX-License-Identifier: GPL-3.0-or-later
//! The App's stage code (part of the StowLock window).
use super::*;

/// The Ready card's one line: "3 jobs passed · 2,263 tests · no secrets ·
/// 4 min 48 s".
pub(super) fn ready_headline(summary: &str, jobs: usize, no_secrets: bool, ms: u128) -> String {
    let mut parts: Vec<String> = Vec::new();
    match jobs {
        0 => {}
        1 => parts.push("1 job passed".into()),
        n => parts.push(format!("{n} jobs passed")),
    }
    // The last "N passed" (or "N tests passed") in the summary.
    let re = crate::re!(r"(\d+) (?:tests? )?passed");
    if let Some(n) = re
        .captures_iter(summary)
        .last()
        .and_then(|c| c[1].parse::<u64>().ok())
    {
        let digits = n.to_string();
        let mut grouped = String::new();
        for (i, ch) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                grouped.push(',');
            }
            grouped.push(ch);
        }
        parts.push(format!("{grouped} test{}", if n == 1 { "" } else { "s" }));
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
        if home && self.env.checked && !self.env.ready() {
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
                self.tab = Tab::Settings;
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
                bug = r.button("Bug Report");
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
        let can_add = self.session.outcome.is_none();
        d.title_with(&title, "", |r| {
            if listed {
                remove_me = r.add(
                    B::button("Remove from list")
                        .enabled(idle)
                        .tip("Takes this project off the list. Nothing is deleted."),
                );
            }
            // Another zip is a new row; this one carries on. (Once pushed,
            // the bottom bar has the same button.)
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
        let beta = self.session.channel == Channel::Beta;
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
                    } else if beta {
                        "BETA"
                    } else {
                        "STABLE"
                    },
                    doc::MUTED,
                    true,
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
                " · {} · {} files · {}",
                st.stack().name(),
                st.files,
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
        // A project with no workflows has nothing for GitHub to build.
        let builds = s
            .stage
            .as_ref()
            .is_none_or(|st| crate::workflows::has_workflows(&st.dir));
        let build = match self.build.as_ref().filter(|w| !w.dismissed && pushed) {
            Some(w) => match &w.status {
                Some(crate::github::Build::Passed { .. }) => Done,
                Some(crate::github::Build::Failed { .. }) => Failed,
                Some(crate::github::Build::None)
                | Some(crate::github::Build::Cancelled { .. })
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
        let mut steps = vec![
            ("Zip", Done),
            ("Where it goes", if staged { Done } else { Active }),
            ("Check", check),
            ("Review", review),
        ];
        if builds {
            steps.push(("GitHub build", build));
        } else if pushed {
            steps.push(("Pushed", Done));
        }
        steps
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

    /// One row per workflow job: waiting, running, passed, failed, or only
    /// on GitHub.
    fn job_lanes(&mut self, d: &mut Doc, dir: &Path) {
        self.ensure_jobs(dir);
        let Some((_, here, only)) = self.session.jobs.clone() else {
            return;
        };
        if here.is_empty() {
            return;
        }
        let running = self.busy.is_some() && self.session.checks.is_none();
        let checks = self.session.checks.clone();
        let tail = checks
            .as_ref()
            .map(|c| c.tests.tail.clone())
            .unwrap_or_default();
        let stopped = checks
            .as_ref()
            .is_some_and(|c| c.tests.status == TestStatus::Cancelled);
        let alone = self.session.rechecking.clone();
        let live = proc::live_label_of(&self.session.slug);
        let current = live
            .strip_prefix('[')
            .and_then(|r| r.split(']').next())
            .map(str::to_string);
        let at = current
            .as_ref()
            .and_then(|c| here.iter().position(|j| j == c));
        let job_secs = proc::live_job_of(&self.session.slug);
        for (i, job) in here.iter().enumerate() {
            let tag = format!("[{job}]");
            let lines: Vec<&str> = tail.lines().filter(|l| l.contains(&tag)).collect();
            // A job left out of a re-check keeps the result it had.
            let left_out = !alone.is_empty() && !alone.contains(job);
            let mut right = String::new();
            let mut fraction = 0.0;
            let (lane, detail) = if left_out {
                self.session
                    .job_memo
                    .get(job)
                    .cloned()
                    .unwrap_or((ui::Lane::NotRun, "Not part of this re-check".into()))
            } else if running {
                match at {
                    Some(a) if i < a => (ui::Lane::Finished, String::new()),
                    Some(a) if i == a => {
                        // Counting down from last time, then up once past it.
                        if let Some((_, el)) = job_secs.as_ref().filter(|(j, _)| j == job) {
                            right = match self.session.usual.get(job) {
                                Some(&u) if *el < u => {
                                    fraction = *el as f32 / u.max(1) as f32;
                                    format!("{} left", super::after_push::clock(u - el))
                                }
                                Some(_) => {
                                    fraction = 0.99;
                                    super::after_push::clock(*el)
                                }
                                None => super::after_push::clock(*el),
                            };
                        }
                        (
                            ui::Lane::Running,
                            live.split_once("] ")
                                .map(|(_, s)| s.to_string())
                                .unwrap_or_default(),
                        )
                    }
                    _ => (ui::Lane::Waiting, String::new()),
                }
            } else if checks.is_none() {
                (ui::Lane::Waiting, String::new())
            } else if lines.iter().any(|l| l.starts_with("Failed: ")) {
                let step = lines
                    .iter()
                    .find(|l| l.starts_with("Failed: "))
                    .and_then(|l| l.split_once("] "))
                    .map(|(_, s)| s.to_string())
                    .unwrap_or_default();
                (ui::Lane::Failed, step)
            } else if stopped {
                (ui::Lane::Stopped, "You stopped the checks".into())
            } else if lines.iter().any(|l| l.starts_with("Passed: ")) {
                let n = lines.iter().filter(|l| l.starts_with("Passed: ")).count();
                (
                    ui::Lane::Passed,
                    format!("{n} step{} passed", if n == 1 { "" } else { "s" }),
                )
            } else if lines.iter().any(|l| l.starts_with("Can't run here")) {
                (
                    ui::Lane::CantRun,
                    "Something it needs isn't on this computer".into(),
                )
            } else {
                (ui::Lane::NotRun, "Nothing in this job ran here".into())
            };
            if !running
                && !left_out
                && matches!(
                    lane,
                    ui::Lane::Passed | ui::Lane::Failed | ui::Lane::CantRun
                )
            {
                self.session
                    .job_memo
                    .insert(job.clone(), (lane, detail.clone()));
            }
            let words = match lane {
                ui::Lane::Waiting | ui::Lane::NotRun if detail.is_empty() => "Waiting".to_string(),
                ui::Lane::Finished => "Ran; its result shows when every job has finished".into(),
                _ => detail.clone(),
            };
            d.lane(job, &words, lane.state(), &right, fraction);
            d.space(4.0);
        }
        for job in &only {
            d.lane(
                job,
                "Runs in a container, so on GitHub only (Settings › Checks › Advanced can run it here)",
                ui::Lane::GitHubOnly.state(),
                "",
                0.0,
            );
            d.space(4.0);
        }
        d.space(4.0);
    }

    /// A finished section as one line you can open: true while it's folded
    /// (so its card isn't drawn). Not foldable: nothing drawn, false.
    fn fold_section(
        &mut self,
        d: &mut Doc,
        key: &'static str,
        title: &str,
        summary: &str,
        foldable: bool,
    ) -> bool {
        if !foldable {
            return false;
        }
        let open = self.session.opened.contains(key);
        if d.fold(title, summary, open) {
            if open {
                self.session.opened.remove(key);
            } else {
                self.session.opened.insert(key);
            }
        }
        d.space(6.0);
        !self.session.opened.contains(key)
    }

    /// While the checks run: a ring counting down from last time, with
    /// what's happening beside it (or the time so far, the first time).
    fn checks_ring(&mut self, d: &mut Doc) {
        let so_far = self
            .session
            .busy_since
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0);
        let eta = super::eta::check_left(&self.session);
        let last: u64 = self.session.usual.values().sum();
        let clock = super::after_push::clock;
        let (frac, big, small, head, line) = match eta {
            Some(e) if e.secs > 0 => (
                so_far as f32 / (so_far + e.secs).max(1) as f32,
                clock(e.secs),
                "left",
                format!("Checking, about {} left", clock(e.secs)),
                format!(
                    "Running the project's GitHub workflow here, one job at a time. Last time the checks took {}.",
                    crate::clock::took(u128::from(last) * 1000)
                ),
            ),
            Some(e) if e.longer => (
                0.99,
                clock(so_far),
                "so far",
                "Taking longer than last time".to_string(),
                format!(
                    "Last time the checks took {}. Slow steps or new tests can make a run longer.",
                    crate::clock::took(u128::from(last) * 1000)
                ),
            ),
            Some(_) => (
                0.99,
                "0:00".to_string(),
                "left",
                "Finishing up".to_string(),
                "The last job is wrapping up, then the secret scan.".to_string(),
            ),
            None => (
                0.0,
                clock(so_far),
                "so far",
                "Checking".to_string(),
                "The first check of this project: it's timing this run so it can count down next time.".to_string(),
            ),
        };
        d.row(|r| {
            r.ring(frac, &big, small, doc::ACCENT);
            r.text(t(head).heading());
        });
        // Its words change as the estimate does: two lines kept, so the
        // job list below stays put.
        d.text(muted(line).lines(2));
        self.repaint_after(Duration::from_secs(1));
    }

    /// The checks passed and nothing's pushed yet.
    pub(super) fn checks_passed(&self) -> bool {
        self.busy.is_none()
            && self.session.outcome.is_none()
            && self
                .session
                .checks
                .as_ref()
                .is_some_and(|c| c.tests.status == TestStatus::Passed && !c.partial)
    }

    /// Push the project on screen: the pop-up shows it going through (or
    /// asks first, when something needs a tick: a public repo, an older
    /// version).
    pub(super) fn push_from_card(&mut self) {
        let id = self.slot_id;
        self.ready = vec![id];
        self.popup_rows(&[id]);
        if self.batch.rows.first().is_some_and(|r| r.will_push()) {
            self.start_push_all();
        }
    }

    /// At the top of Stage once the checks pass: ready, and the push button
    /// right there (or what's in the way).
    fn ready_card(&mut self, d: &mut Doc) {
        let Some(c) = self.session.checks.clone() else {
            return;
        };
        let blockers = self.push_blockers_now();
        if !blockers.is_empty() {
            d.banner(doc::ERROR, |d| {
                d.text(t("Can't push yet").heading().tone(doc::ERROR));
                for b in &blockers {
                    d.text(b.as_str());
                }
            });
            d.space(8.0);
            return;
        }
        let tag = self.session.tag.trim().to_string();
        let jobs = self
            .session
            .jobs
            .as_ref()
            .map(|(_, here, _)| here.len())
            .unwrap_or(0);
        let headline = ready_headline(
            &c.tests.summary,
            jobs,
            c.secrets.is_empty(),
            c.tests.duration.as_millis(),
        );
        let (mut push, mut review) = (false, false);
        d.card_active(true, |d| {
            d.row(|r| {
                r.picture("seal", 56, "Checks passed");
                r.text(t("Ready to push").display());
                r.fill();
            });
            // The headline; the full summary is in the Checks row.
            d.text(headline);
            d.space(6.0);
            d.row_wrap(|r| {
                let label = if tag.is_empty() {
                    "Push to GitHub".to_string()
                } else {
                    format!("Push {tag} to GitHub")
                };
                push |= r.add(B::primary(&label).icon(ui::icon::UPLOAD).glow(true));
                review |= r.button_icon(ui::icon::FILE_TEXT, "Review files first");
                r.text(muted("Ctrl+Enter pushes").small());
            });
        });
        // Ctrl+Enter here, unless a pop-up or Ctrl+K has it.
        if self.ready.is_empty()
            && self.palette.is_none()
            && self.key(crate::gui::keys::ENTER, true)
        {
            push = true;
        }
        if push {
            self.push_from_card();
        } else if review {
            self.open_review();
        }
        d.space(10.0);
    }

    /// The project's workflow jobs: those run here, in order, and those
    /// that run only on GitHub (read once per staged folder).
    pub(super) fn ensure_jobs(&mut self, dir: &Path) {
        if self.session.jobs.as_ref().is_none_or(|(d, _, _)| d != dir) {
            let containers = self.config.container_jobs && crate::preflight::containers_available();
            let (here, only) = match crate::workflows::plan_with(dir, containers) {
                Some(plan) => {
                    let mut here: Vec<String> = Vec::new();
                    for st in &plan.steps {
                        if !here.contains(&st.job) {
                            here.push(st.job.clone());
                        }
                    }
                    (here, plan.github_only_jobs())
                }
                None => (Vec::new(), Vec::new()),
            };
            self.session.jobs = Some((dir.to_path_buf(), here, only));
        }
    }

    /// The side panel: this release, what to do when a check fails, and the
    /// project's last pushes.
    fn release_panel(&mut self, d: &mut Doc) {
        let s = self.session.clone();
        let failed = s
            .checks
            .as_ref()
            .is_some_and(|c| c.tests.status == TestStatus::Failed);
        if failed && s.outcome.is_none() {
            d.card(|d| {
                d.heading("Fixing it");
                for (i, line) in [
                    "Copy for AI, and paste it into the project's own chat.",
                    "Drop the fixed zip here (or anywhere on this window).",
                    "Re-check just the failed job: quicker while fixing.",
                    "One full check, then review and push.",
                ]
                .iter()
                .enumerate()
                {
                    d.text(format!("{}. {line}", i + 1));
                }
            });
        }
        // The release before this one (never this one's own tag).
        let prev = self
            .existing_tags()
            .into_iter()
            .chain(
                self.projects
                    .iter()
                    .find(|p| p.slug.eq_ignore_ascii_case(&s.slug))
                    .and_then(|p| p.last_tag.clone()),
            )
            .find(|t| t.trim() != s.tag.trim());
        d.card(|d| {
            d.heading("This release");
            let tag = s.tag.trim();
            let fact = |d: &mut Doc, k: &str, v: Txt| {
                d.row(|r| {
                    r.text(muted(k).width(96));
                    r.text(v.elide());
                });
            };
            fact(
                d,
                "Version",
                t(if tag.is_empty() { "no release" } else { tag })
                    .mono()
                    .small(),
            );
            if let Some(p) = &prev {
                fact(d, "After", t(p).mono().small());
            }
            if let Some(ch) = s.stage.as_ref().and_then(|st| st.changes.as_ref()) {
                fact(d, "Changes", t(ch.short()).tip(ch.summary()));
            }
            let scan = match &s.checks {
                Some(c) if c.secrets.is_empty() => t("None found").tone(doc::SUCCESS),
                Some(c) => t(format!("{} to look at", c.secrets.len())).tone(doc::ERROR),
                None => muted("After the checks"),
            };
            fact(d, "Secret scan", scan);
        });
        let pushes: Vec<PushRecord> = self
            .history
            .pushes
            .iter()
            .rev()
            .filter(|r| r.slug.eq_ignore_ascii_case(&s.slug))
            .take(3)
            .cloned()
            .collect();
        if !pushes.is_empty() {
            d.card(|d| {
                d.heading("Last pushes");
                for r in &pushes {
                    d.row(|row| {
                        row.icon(ui::icon::CHECK, doc::SUCCESS);
                        row.text(t(r.tag.clone().unwrap_or_else(|| "(no tag)".into())).mono());
                        row.fill();
                        row.text(muted(r.when()).small());
                    });
                }
            });
        }
    }

    /// The work for the current step.
    fn stage_body(&mut self, d: &mut Doc) {
        d.space(8.0);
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
        let pushed = self.session.outcome.is_some();
        if let Some(out) = self.session.outcome.clone() {
            self.completion_card(d, &out);
            d.space(8.0);
            self.after_push_cards(d);
        }
        // Once staged, the route is done: a one-line summary you can reopen.
        let staged = self.session.stage.is_some();
        if pushed {
            self.session.edit_route = false;
        }
        if staged && !self.session.edit_route && !self.session.archive_only {
            // One line: where it goes, and a way back to the route.
            let mut edit = false;
            let to = if self.session.owner.is_empty() {
                self.session.slug.clone()
            } else {
                format!("github.com/{}/{}", self.session.owner, self.session.slug)
            };
            d.row(|r| {
                r.text(muted("Goes to").small());
                r.text(t(to).mono().small().elide());
                if !pushed {
                    edit |= r.add(B::link("Edit").name("Edit route and details"));
                }
                r.fill();
            });
            if edit {
                self.session.edit_route = true;
            }
            d.space(8.0);
        } else {
            self.routing_card(d);
            d.space(8.0);
        }
        if !self.session.archive_only {
            if !staged || self.session.edit_route {
                self.details_card(d);
                d.space(8.0);
            }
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

    pub(super) fn routing_card(&mut self, d: &mut Doc) {
        let mut slug_changed = false;
        let mut owner_changed = false;
        let staged = self.session.stage.is_some();
        let dest = if self.session.archive_only {
            format!("~/…/_archive/{}/", self.session.slug)
        } else {
            format!(
                "{}/{}",
                util::tilde(&self.config.workspace()),
                self.session.slug
            )
        };
        let remote = if self.session.archive_only {
            "not pushed".to_string()
        } else {
            format!(
                "github.com/{}/{}",
                if self.session.owner.is_empty() {
                    "<sign in>"
                } else {
                    &self.session.owner
                },
                self.session.slug
            )
        };
        let remote_tone = if self.session.archive_only {
            doc::MUTED
        } else {
            doc::ACCENT
        };
        // Only repos that are on GitHub now; local folders stand in only
        // when GitHub's list couldn't be loaded.
        let gh_list = self.github_repos(&self.session.owner).cloned();
        let from_github = gh_list.is_some();
        let mut names: Vec<String> =
            gh_list.unwrap_or_else(|| self.projects.iter().map(|p| p.slug.clone()).collect());
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let owner_key = self.session.owner.to_ascii_lowercase();
        let loading = self.repos_loading.contains(&owner_key);
        let stale = self.repos_stale.contains(&owner_key);
        let note = if loading {
            "Loading your repos from GitHub…".to_string()
        } else if !from_github {
            "Couldn't reach GitHub: showing folders on this computer".to_string()
        } else if stale {
            "Couldn't reach GitHub: this list may be out of date".to_string()
        } else if names.is_empty() {
            "No repos on GitHub yet".to_string()
        } else {
            format!("Or pick one of yours on GitHub ({})", self.session.owner)
        };
        let mut owners: Vec<String> = self.env.accounts.iter().map(|a| a.login.clone()).collect();
        if let Some(l) = &self.env.login {
            if !owners.contains(l) {
                owners.insert(0, l.clone());
            }
        }
        owners.extend(self.env.orgs.iter().cloned());
        let mut reload = false;
        let archive_only = self.session.archive_only;
        let sess = &mut self.session;
        d.card(|d| {
            // The zip and the NEW REPO / BETA badges are in the header above.
            d.heading("Where it goes");
            // One line per hop so long names shorten with … instead of
            // breaking mid-word.
            for (label, text, tone) in [("Folder", &dest, doc::NORMAL), ("GitHub", &remote, remote_tone)] {
                d.row(|r| {
                    r.text(muted(label).width(90));
                    r.text(t(text).mono().tone(tone).elide().tip(text.as_str()));
                });
            }
            d.space(4.0);
            d.setting("Repo name", &note, |r| {
                let typed = r.input_enabled("Repository name", &mut sess.slug, "my-project", !staged);
                if typed.changed {
                    // Existing repos keep their exact name; anything else is
                    // formatted as it's typed (no capitals, spaces → hyphens).
                    let now = sess.slug.clone();
                    if !names.iter().any(|n| n == &now) {
                        sess.slug = detect::format_typing(&now);
                    }
                    slug_changed = true;
                }
                if typed.enter && !names.iter().any(|n| n == &sess.slug) {
                    let fin = detect::finish_name(&sess.slug);
                    if fin != sess.slug {
                        sess.slug = fin;
                        slug_changed = true;
                    }
                }
                let mut options = vec!["Existing…".to_string()];
                options.extend(names.iter().cloned());
                let mut sel = names.iter().position(|n| *n == sess.slug).map_or(0, |i| i + 1);
                if r.combo_enabled("Existing repository", &options, &mut sel, !staged) && sel > 0 {
                    sess.slug = names[sel - 1].clone();
                    slug_changed = true;
                }
                reload = r.add(
                    B::button("")
                        .icon(ui::icon::REFRESH)
                        .enabled(!loading && !staged)
                        .name("Reload your repos from GitHub")
                        .tip("Reload your repos from GitHub"),
                );
            });
            if !archive_only {
                let mut sel = owners.iter().position(|o| *o == sess.owner).unwrap_or(0);
                let shown: Vec<String> = if owners.is_empty() { vec!["Sign in first".into()] } else { owners.clone() };
                d.setting("Push to", "", |r| {
                    if r.combo_enabled("Owner", &shown, &mut sel, !staged && !owners.is_empty()) {
                        sess.owner = owners[sel].clone();
                        owner_changed = true;
                    }
                });
            }
            if let Some(problem) = detect::name_problem(&sess.slug) {
                d.text(t(problem).tone(doc::ERROR).small());
            }
            d.row(|r| {
                if r.tick_enabled(&mut sess.archive_only, "Archive only (already uploaded; nothing is pushed)", !staged)
                    && sess.archive_only
                {
                    // Fill in the version found in the zip, if the user hasn't typed one.
                    if sess.tag.trim().is_empty() || sess.tag_auto {
                        if let Some(v) = &sess.found_version {
                            sess.tag = v.tag.clone();
                            sess.tag_auto = true;
                        }
                    }
                }
            });
            if sess.mode == Mode::New && sess.local_exists && sess.local_is_ours && !sess.archive_only && !staged {
                d.text(muted("This replaces your earlier staging of this project that wasn't pushed. The old copy goes to the Trash."));
            } else if sess.deleted_on_github && !sess.archive_only && !staged {
                let (owner, slug) = (sess.owner.clone(), sess.slug.clone());
                d.banner(doc::WARNING, |d| {
                    d.text(t(format!("This repo was deleted on GitHub: github.com/{owner}/{slug}")).strong());
                    d.text(muted("It isn't an update any more. Create it again, or type another name above."));
                    d.row(|r| {
                        r.tick(&mut sess.replace_local, "Create it again from this zip (the old folder goes to the Trash)");
                    });
                });
            } else if sess.mode == Mode::New && sess.local_exists && !sess.archive_only && !staged {
                d.text(t("A folder with this name already exists in your workspace but isn't on GitHub.").tone(doc::WARNING));
                d.row(|r| {
                    r.tick(&mut sess.replace_local, "Replace the existing folder (moved to the Trash)");
                });
            }
        });
        if self.session.mode == Mode::Update && !self.session.archive_only {
            let last = self.history.last_for(&self.session.slug);
            let tag = self.existing_tags().into_iter().next();
            let mut txt = String::from("Update detected: this goes to the existing repo.");
            if let Some(t) = tag {
                txt.push_str(&format!(" Latest tag {t}."));
            }
            if let Some(l) = last {
                txt.push_str(&format!(" Last pushed {}.", l.when()));
            }
            d.text(t(txt).tone(doc::SUCCESS));
        }
        // The first look at the route loads your repos (at most now and then).
        if !staged && !self.existing_open {
            self.existing_open = true;
            let o = self.session.owner.clone();
            self.refresh_repos(&o, false);
        }
        if reload {
            let o = self.session.owner.clone();
            self.refresh_repos(&o, true);
        }
        if slug_changed || owner_changed {
            self.recompute_mode();
            if owner_changed && !self.session.owner.is_empty() {
                let owner = self.session.owner.clone();
                self.refresh_repos(&owner, true);
            }
        }
    }

    pub(super) fn details_card(&mut self, d: &mut Doc) {
        let mode = self.session.mode;
        let tags = self.existing_tags();
        let prefix = self.config.tag_prefix.clone();
        let sess = &mut self.session;
        d.card(|d| {
            d.heading("Details");
            if mode == Mode::New {
                d.setting("Description", "", |r| {
                    r.input("Description", &mut sess.description, "");
                });
                d.setting("Topics", "", |r| {
                    r.input("Topics", &mut sess.topics, "rust, cli, linux");
                });
                let licences = ["none", "MIT", "GPL-3.0"];
                let shown = vec!["None".to_string(), "MIT".to_string(), "GNU GPL v3".to_string()];
                let mut sel = licences.iter().position(|l| *l == sess.license).unwrap_or(0);
                d.setting("License", "", |r| {
                    if r.combo("License", &shown, &mut sel) {
                        sess.license = licences[sel].to_string();
                    }
                });
                let mut vis = usize::from(!sess.private);
                d.setting("Visibility", "", |r| {
                    if r.segmented("Visibility", &["Private", "Public"], &mut vis) {
                        sess.private = vis == 0;
                    }
                });
            }
            let mut new_tag: Option<String> = None;
            let mut chan = usize::from(sess.channel == Channel::Beta);
            let from = sess
                .found_version
                .as_ref()
                .filter(|fv| sess.tag.trim() == fv.tag)
                .map(|fv| format!("From {} in the zip", fv.source))
                .unwrap_or_default();
            d.setting("Version", &from, |r| {
                if r.segmented("Release channel", &["Stable", "Beta"], &mut chan) {
                    sess.channel = if chan == 1 { Channel::Beta } else { Channel::Stable };
                }
                r.input_width("Version", &mut sess.tag, "optional, e.g. v0.1.0", 170);
            });
            let (ls, lb) = version::latest(&tags, &prefix);
            let latest = match (&ls, &lb) {
                (None, None) => "No releases on GitHub yet".to_string(),
                (Some(s), None) => format!("Latest on GitHub: {s}"),
                (None, Some(b)) => format!("Latest on GitHub: {b} (beta)"),
                (Some(s), Some(b)) => format!("Latest on GitHub: {s} · {b} (beta)"),
            };
            let (fix, feature) = version::next_choices(&tags, sess.channel, &prefix);
            // With no release yet there's nothing to count on from: the zip's
            // own version (or what you type) stands.
            let any = ls.is_some() || lb.is_some();
            d.row(|r| {
                r.text(muted(latest).small());
                r.fill();
                if any {
                    if sess.tag.trim() != fix && r.small(&format!("Next fix: {fix}")) {
                        new_tag = Some(fix.clone());
                    }
                    if sess.tag.trim() != feature && r.small(&format!("Next feature: {feature}")) {
                        new_tag = Some(feature.clone());
                    }
                }
            });
            if sess.outcome.is_none() {
                if let Some(newer) = version::newer_existing(&sess.tag, &prefix, &tags) {
                    let now = sess.tag.trim().to_string();
                    d.banner(doc::WARNING, |d| {
                        d.text(format!(
                            "{now} counts as older than {newer}, so people on {newer} won't be offered it."
                        ));
                        d.row(|r| {
                            if r.button(&format!("Use {fix}")) {
                                new_tag = Some(fix.clone());
                            }
                            if r.button(&format!("Use {feature}")) {
                                new_tag = Some(feature.clone());
                            }
                        });
                    });
                }
            }
            if let Some(t) = new_tag {
                sess.tag = t;
            }
            if sess.tag != sess.last_tag {
                sess.last_tag = sess.tag.clone();
                if let Some(v) = version::parse_tag(&sess.tag, &prefix) {
                    sess.channel = if v.pre.is_empty() { Channel::Stable } else { Channel::Beta };
                }
                if !sess.commit_edited {
                    sess.commit_msg = version::default_commit_message(mode == Mode::New, &sess.tag);
                }
            }
            d.setting("Commit message", "", |r| {
                if r.input("Commit message", &mut sess.commit_msg, "").changed {
                    sess.commit_edited = true;
                }
            });
            d.setting("After push", "", |r| {
                r.tick(&mut sess.archive_after, "Archive the zip");
                if sess.archive_after {
                    if r.radio(sess.archive_move, "Move") {
                        sess.archive_move = true;
                    }
                    if r.radio(!sess.archive_move, "Copy") {
                        sess.archive_move = false;
                    }
                }
            });
            if sess.outcome.is_some() {
                // Pushed: the tag exists because this push just made it.
                let next = version::suggest(&tags, sess.channel, &prefix);
                d.text(muted(format!("Pushed as {}. The next update would be {next}.", sess.tag)).small());
            } else if let Err(e) = version::validate(&sess.tag, sess.channel, &prefix, &tags) {
                d.text(t(e).tone(doc::ERROR).small());
            }
            if mode == Mode::New && !sess.private {
                d.text(t("Public: anyone can see this repo. Secret-scan hits can't be overridden.").tone(doc::WARNING).small());
            }
        });
    }

    pub(super) fn results_card(&mut self, d: &mut Doc) {
        // Before staging: the step rail above already shows where things
        // are, so this only says what happens next.
        let Some(st) = self.session.stage.clone() else {
            let busy = self.busy.clone();
            d.card_active(busy.is_some(), |d| {
                d.heading("Next");
                if let Some(b) = &busy {
                    d.row(|r| {
                        r.spinner();
                        r.text(b.as_str());
                    });
                } else {
                    d.text(muted("Click Stage & check to unpack the zip into its project folder and run the checks. Nothing goes to GitHub yet."));
                }
            });
            return;
        };
        // Once the checks have run, Unpacked folds to one line (unless a file
        // needs your attention).
        let unpacked_sum = st
            .changes
            .as_ref()
            .map(|ch| format!("Changes: {}", ch.summary()))
            .into_iter()
            .chain(st.notes.iter().cloned())
            .chain(st.cleanup.lines())
            .collect::<Vec<_>>()
            .join(" · ");
        let quiet = st.warn_files.is_empty() && st.block_files.is_empty();
        let ran = self.session.checks.is_some() && self.busy.is_none();
        if !self.fold_section(d, "unpacked", "Unpacked", &unpacked_sum, ran && quiet) {
            let mut toggle = false;
            let show = self.session.show_changes;
            d.card(|d| {
                d.heading("Unpacked");
                for n in st.notes.iter().chain(st.cleanup.lines().iter()) {
                    d.row(|r| {
                        r.icon(ui::icon::CHECK, doc::SUCCESS);
                        r.text(t(n).tone(doc::SUCCESS).small());
                    });
                }
                if let Some(ch) = &st.changes {
                    d.row(|r| {
                        r.text(t(format!("Changes: {}", ch.summary())).strong());
                        if ch.total() > 0 {
                            toggle = r.small(if show { "Hide files" } else { "Show files" });
                        }
                        r.fill();
                    });
                    if show {
                        for f in &ch.added {
                            d.text(t(format!("+ {f}")).mono().tone(doc::SUCCESS));
                        }
                        for f in &ch.changed {
                            d.text(t(format!("~ {f}")).mono().tone(doc::WARNING));
                        }
                        for f in &ch.removed {
                            d.text(t(format!("− {f}")).mono().tone(doc::ERROR));
                        }
                    }
                }
                for (f, n) in &st.warn_files {
                    d.text(t(format!("Large file: {f} ({})", util::human_size(*n))).tone(doc::WARNING));
                }
                for (f, n) in &st.block_files {
                    d.text(
                        t(format!(
                            "Over GitHub's 100 MB limit: {f} ({}). Remove it or add it to .gitignore.",
                            util::human_size(*n)
                        ))
                        .tone(doc::ERROR),
                    );
                }
            });
            if toggle {
                self.session.show_changes = !show;
            }
        }
        // ---- checks: folded to one line once they've passed
        let passed = self
            .session
            .checks
            .as_ref()
            .is_some_and(|c| c.tests.status == TestStatus::Passed && !c.partial)
            && self.busy.is_none();
        let checks_sum = self
            .session
            .checks
            .as_ref()
            .map(|c| {
                format!(
                    "{} · {}",
                    crate::preflight::summary_detail(&c.tests.summary),
                    crate::clock::took(c.tests.duration.as_millis())
                )
            })
            .unwrap_or_default();
        let checks_folded = self.fold_section(d, "checks", "Checks", &checks_sum, passed);
        let working = self.busy.is_some();
        if !checks_folded {
            // How the checks run, at a glance.
            let c = &self.config;
            let mut how = Vec::new();
            if c.clean_test_home {
                if c.sandbox_checks && crate::sandbox::available() {
                    how.push("Sandboxed");
                }
                how.push("clean home");
            }
            if c.github_fonts {
                how.push("GitHub's fonts");
            }
            let mut line = how.join(" · ");
            if let Some(f) = line.get_mut(0..1) {
                f.make_ascii_uppercase();
            }
            let group = |me: &mut Self, d: &mut Doc| {
                d.heading_with("Checks, like GitHub", |r| {
                    if !line.is_empty() {
                        r.text(muted(line.clone()).small());
                        r.help("How close to GitHub's machine the checks run.\n\nSandboxed: the project's code can't touch your files, desktop or network.\nClean home: a fresh, empty home folder, so none of your own settings leak in.\nGitHub's fonts: the same fonts GitHub's machines have, for tests that draw text.\n\nChange these in Settings › Checks.");
                    }
                });
                d.space(4.0);
                if me.session.checks.is_none() && me.busy.is_some() {
                    me.checks_ring(d);
                    d.space(8.0);
                }
                me.job_lanes(d, &st.dir);
                match me.session.checks.clone() {
                    None => {
                        if me.busy.is_none() {
                            d.text(muted("Checks haven't run yet."));
                        }
                        // The newest output, so a slow or stuck step is easy to see.
                        if me.busy.is_some() {
                            let lines = proc::live_lines_of(&me.session.slug);
                            if !lines.is_empty() {
                                d.inset(|d| {
                                    // A long row of test dots is cut down to fit,
                                    // so the line ends with its "[ 45%]", not "…".
                                    let max = ((d.width() - 120.0) / 7.8).max(20.0) as usize;
                                    for l in &lines {
                                        d.text(
                                            t(super::eta::fit_progress(l, max))
                                                .mono()
                                                .small()
                                                .muted()
                                                .elide(),
                                        );
                                    }
                                });
                            }
                            me.repaint_after(Duration::from_millis(500));
                        }
                    }
                    Some(c) => me.check_results(d, &st, &c),
                }
            };
            d.card_active(working, |d| group(self, d));
        }
        if self.session.outcome.is_some() {
            return;
        }
        // ---- try it
        if self.fold_section(
            d,
            "try",
            "Try it first",
            "Run the project, open its folder or editor, or check again",
            passed,
        ) {
            return;
        }
        let running = self.run_child.is_some();
        let idle = self.busy.is_none();
        let (mut run, mut stop, mut open, mut editor, mut recheck, mut save_cmd) =
            (false, false, false, false, false, false);
        let mut pe = self.session.pass_env;
        let pe_was = pe;
        let cmd = &mut self.session.run_cmd;
        d.card(|d| {
            d.heading("Try it before pushing");
            d.setting("Run command", "", |r| {
                let typed = r.input_mono("Run command", cmd, "e.g. cargo run");
                save_cmd = typed.enter;
                run |= typed.enter;
            });
            d.row_wrap(|r| {
                if !running {
                    run |= r.button_icon(ui::icon::PLAY, "Run");
                } else {
                    stop = r.button_icon(ui::icon::X, "Stop");
                }
                open = r.button_icon(ui::icon::FOLDER_OPEN, "Open folder");
                editor = r.button_icon(ui::icon::PEN, "Open in editor");
                recheck = r.button_enabled(idle, ui::icon::REFRESH, "Re-check");
            });
            d.row(|r| {
                r.tick(
                    &mut pe,
                    "Pass my environment (keys and tokens) to Run and tests",
                );
            });
            d.text(muted("Run executes this project's code on your computer.").small());
        });
        if save_cmd || run {
            let slug = self.session.slug.clone();
            let cmd = self.session.run_cmd.clone();
            let _ = ProjectsState::update(&self.paths, &slug, |p| p.run_command = Some(cmd));
        }
        if run && !running {
            match pipeline::run_in_terminal(&st.dir, &self.session.run_cmd, self.session.pass_env) {
                Ok(c) => {
                    self.run_child = Some(c);
                    HealthState::record(&self.paths, "Run/Editor", true, "");
                }
                Err(e) => {
                    HealthState::record(&self.paths, "Run/Editor", false, &e);
                    self.fail(&e, "run");
                }
            }
        }
        if stop {
            if let Some(mut c) = self.run_child.take() {
                let _ = c.kill();
            }
        }
        if open {
            let _ = proc::xdg_open(&st.dir.display().to_string());
        }
        if editor {
            match pipeline::open_in_editor(&st.dir) {
                Ok(_) => HealthState::record(&self.paths, "Run/Editor", true, ""),
                Err(e) => {
                    HealthState::record(&self.paths, "Run/Editor", false, &e);
                    self.fail(&e, "editor");
                }
            }
        }
        if recheck {
            self.recheck();
        }
        if pe != pe_was {
            self.session.pass_env = pe;
            let slug = self.session.slug.clone();
            let _ = ProjectsState::update(&self.paths, &slug, |p| p.pass_env = pe);
        }
    }

    /// The checks' result: the verdict, anything secret-looking, what to do
    /// next, and the output.
    /// A job GitHub runs in a container (an Arch image, say) that didn't
    /// run here: one button turns on Container jobs, installs podman if it's
    /// missing (after your password prompt) and checks just those jobs.
    /// `own_card`: on its own (under "Ready to push"), not inside the results.
    pub(super) fn container_offer(&mut self, d: &mut Doc, c: &Checks, own_card: bool) {
        let jobs = container_only_jobs(&c.tests.tail);
        if jobs.is_empty() {
            return;
        }
        let podman = crate::preflight::containers_available();
        let names = match jobs.as_slice() {
            [one] => format!("\"{one}\" runs"),
            many => format!("{} jobs run", many.len()),
        };
        let idle = self.busy.is_none() && !self.tools_busy;
        let mut go = false;
        let tools_busy = self.tools_busy && self.after_podman.is_some();
        let body = |d: &mut Doc| {
            d.row(|r| {
                r.icon(ui::icon::INFO, doc::INFO);
                r.text(format!("{names} in a container on GitHub, so not here yet"));
                r.fill();
                go = r.add(
                    B::button("Run it here")
                        .icon(ui::icon::PLAY)
                        .enabled(idle)
                        .name("Run the container jobs here"),
                );
            });
            d.text(
                muted(if podman {
                    "Checks it here in the same image as GitHub (with podman), so problems that show only there, like different fonts, turn up before you push. It turns on Settings › Checks › Container jobs."
                } else {
                    "Installs podman (after your password prompt), turns on Settings › Checks › Container jobs and checks it here in the same image as GitHub, so problems that show only there turn up before you push. The first run downloads the image."
                })
                .small(),
            );
            if tools_busy {
                d.row(|r| {
                    r.spinner();
                    r.text("Installing podman (approve the password prompt)…");
                });
            }
        };
        if own_card {
            d.card(body);
            d.space(8.0);
        } else {
            d.inset(body);
        }
        if go {
            self.run_containers_here(jobs);
        }
    }

    /// "Run it here": Container jobs on, podman installed if it's missing
    /// (after the password prompt), then just those jobs checked.
    pub(super) fn run_containers_here(&mut self, jobs: Vec<String>) {
        if !self.config.container_jobs {
            self.config.container_jobs = true;
            self.save_config();
        }
        if crate::preflight::containers_available() {
            self.recheck_jobs(jobs);
        } else {
            self.after_podman = Some(jobs);
            self.install_tools(vec!["podman".to_string()], false);
        }
    }

    fn check_results(&mut self, d: &mut Doc, st: &StageResult, c: &Checks) {
        let failed = c.tests.status == TestStatus::Failed;
        let stopped = c.tests.status == TestStatus::Cancelled;
        let cant_run =
            c.tests.status == TestStatus::Skipped && c.tests.summary.starts_with("Can't run here");
        let (txt, tone) = match c.tests.status {
            TestStatus::Passed => ("Checks passed", doc::SUCCESS),
            TestStatus::Failed => ("Checks failed", doc::ERROR),
            TestStatus::Skipped if cant_run => ("Can't run here", doc::WARNING),
            TestStatus::Skipped => ("Checks skipped", doc::MUTED),
            TestStatus::Cancelled => ("Checks stopped", doc::WARNING),
        };
        let rust_project = st.stack() == crate::detect::Stack::Rust;
        if let (true, Some(crate::rustcheck::RustState::UpdateAvailable { have, newest })) =
            (rust_project, &self.rust)
        {
            d.text(muted(format!(
                "Your Rust ({have}) is older than the newest ({newest}), which GitHub uses: it may catch warnings this check didn't. Update Rust and Re-check to be sure."
            )).small());
        }
        if failed {
            // A plain headline: what failed, and where.
            let tests = crate::preflight::failed_tests(&c.tests.tail);
            let jobs = crate::preflight::failed_jobs(&c.tests.tail);
            let what = match tests.len() {
                0 => "A check failed".to_string(),
                1 => "1 test failed".to_string(),
                n => format!("{n} tests failed"),
            };
            let place = match jobs.len() {
                0 => String::new(),
                1 => format!(" in the {} job", jobs[0]),
                _ => format!(" in {}", jobs.join(" and ")),
            };
            d.text(t(format!("{what}{place}")).heading());
        }
        d.row(|r| {
            r.badge(txt, tone);
            r.fill();
        });
        // On its own line: a long job name in it wraps inside the card.
        let summary = if stopped {
            "You stopped the checks before they finished. Nothing was pushed.".to_string()
        } else {
            // The badge above already says Passed or Skipped.
            format!(
                "{} · {}",
                crate::preflight::summary_detail(&c.tests.summary),
                crate::clock::took(c.tests.duration.as_millis())
            )
        };
        d.text(muted(summary));
        if c.partial {
            let idle = self.busy.is_none();
            let mut full = false;
            d.banner(doc::WARNING, |d| {
                d.text("Only the failed job was re-checked. Run the full check before pushing.");
                if idle {
                    d.row(|r| {
                        full = r.add(B::primary("Run the full check").icon(ui::icon::REFRESH))
                    });
                }
            });
            if full {
                self.recheck();
            }
        }
        // Anything secret-looking comes before the advice: it blocks the push
        // whatever the tests say.
        d.space(4.0);
        self.secrets_block(d, c);
        if cant_run {
            d.text("Something this step needs isn't on this computer, so it couldn't run here. That doesn't mean your project is broken. Install what's missing and Re-check, or push: GitHub runs this step with everything installed, and StowLock watches the build.");
            if c.tests.summary.contains('`') {
                d.text(muted("If it's a Python tool, listing it in the project's requirements file lets StowLock install it here too, in its own environment.").small());
            }
        }
        if c.tests.status == TestStatus::Passed && c.tests.summary.contains("can't run here") {
            d.text(muted("Everything that could run here passed. GitHub runs the rest, and StowLock watches the build. Nothing to install unless you want to run those steps here too.").small());
        }
        if let Some(h) = c
            .tests
            .hint
            .clone()
            .filter(|h| h.starts_with("sudo pacman -S"))
        {
            let packages = crate::preflight::pacman_packages(&h);
            self.install_button(d, &packages, true);
        }
        if let Some(h) = &c.tests.hint {
            // Python and Node tools: one click, into StowLock's tools folder.
            let for_checks = h.starts_with("pip install ") || h.starts_with("npm install -g ");
            if for_checks {
                let label = format!(
                    "Install {} for checks",
                    h.split_whitespace().last().unwrap_or("it")
                );
                let can = !self.tools_busy && self.busy.is_none();
                let busy = self.tools_busy;
                let mut go = false;
                d.row(|r| {
                    go = r.add(B::primary(&label).enabled(can).tip("Into StowLock's own tools folder: no password, nothing system-wide. Then the checks run again."));
                    if busy {
                        r.spinner();
                    }
                });
                if go {
                    self.install_for_checks(h.clone());
                }
            }
            if is_command(h) {
                let optional = c.tests.status == TestStatus::Passed || cant_run;
                let mut copy = false;
                d.row(|r| {
                    if optional {
                        r.text(muted("Optional, to run it here too:").small());
                    }
                    r.text(t(h).mono());
                    copy = r.small("Copy");
                });
                if copy {
                    self.copy(h);
                }
            } else {
                // An explanation, not something to paste into a terminal.
                d.inset(|d| d.text(t(h).small()));
            }
        }
        let sandbox_stopped = failed && c.tests.summary.contains(crate::preflight::SANDBOX_BLOCKED);
        if sandbox_stopped {
            // Not the project's fault: no AI prompt, a way to check without it.
            let mut again = false;
            let idle = self.busy.is_none();
            let ov = &mut self.session.override_tests;
            d.banner(doc::WARNING, |d| {
                d.text(t("StowLock's sandbox blocked this, not your project").strong());
                d.text("A step tried to write somewhere the sandbox keeps read-only. GitHub's machine allows that, so it will most likely pass there. There's nothing to fix in the project.");
                d.row(|r| {
                    again = r.add(
                        B::primary("Re-check without the sandbox")
                            .icon(ui::icon::REFRESH)
                            .enabled(idle)
                            .tip("Runs the checks once without the sandbox. The setting stays on."),
                    );
                });
                d.row(|r| {
                    r.tick(ov, "Push anyway: it's the sandbox, not the project");
                });
            });
            if again {
                self.recheck_without_sandbox();
            }
        } else if failed || stopped {
            // Safer choices first; pushing anyway comes last.
            let (mut pick, mut recheck, mut report, mut open, mut copy_ai) =
                (false, false, false, false, false);
            let mut only: Option<String> = None;
            let machine = c.tests.summary.contains(crate::preflight::MACHINE_SPECIFIC);
            let jobs = crate::preflight::failed_jobs(&c.tests.tail);
            let several = c.tests.summary.contains(" · jobs: ") || c.partial;
            let idle = self.busy.is_none();
            let ov = &mut self.session.override_tests;
            d.banner(doc::WARNING, |d| {
                d.text(t("What to do next").strong());
                if stopped {
                    d.text("Run the checks again when you're ready, or load another zip.");
                    d.row(|r| {
                        recheck |= r.add(B::primary("Re-check").icon(ui::icon::REFRESH));
                        pick |= r.button_icon(ui::icon::UPLOAD, "Load another zip…");
                        open |= r.button_icon(ui::icon::FOLDER_OPEN, "Open folder");
                    });
                    d.row(|r| {
                        r.tick(ov, "Push without the checks: I know it's safe");
                    });
                    return;
                }
                if machine {
                    d.text(t("These failures look specific to this computer, not the project: they mention a running program or your home folder. They'll likely pass on GitHub. Quit the running copy and Re-check, or push anyway.").tone(doc::WARNING));
                }
                d.text("1. Copy for AI, paste it into your AI chat, and load the fixed zip it gives you. The failed attempt is kept, never lost.");
                d.text("2. Or fix it in the project folder yourself, then Re-check.");
                d.text("3. If it looks like StowLock's fault, send a bug report.");
                d.row_wrap(|r| {
                    copy_ai = r.add(
                        B::primary("Copy for AI")
                            .icon(ui::icon::COPY)
                            .tip("Copies the failed checks and their messages, with a request to fix the project"),
                    );
                    pick |= r.button_icon(ui::icon::UPLOAD, "Load a fixed zip…");
                    open |= r.button_icon(ui::icon::FOLDER_OPEN, "Open folder");
                    recheck |= r.button_icon(ui::icon::REFRESH, "Re-check");
                    report |= r.button_icon(ui::icon::BUG, "Bug report");
                });
                // Re-check only what failed: quicker while fixing.
                if several && idle && !jobs.is_empty() {
                    d.row_wrap(|r| {
                        for job in &jobs {
                            if r.add(
                                B::button(&format!("Re-check \"{job}\" only"))
                                    .icon(ui::icon::REFRESH)
                                    .tip("Runs just this job again: quicker while you fix it. The full check runs before you push."),
                            ) {
                                only = Some(job.clone());
                            }
                        }
                    });
                }
                d.row(|r| {
                    r.tick(ov, "Push anyway: I know why the checks fail and it's safe");
                });
            });
            if copy_ai {
                let lines: Vec<String> = c.tests.tail.lines().map(|l| l.to_string()).collect();
                let prompt = report::project_fix_prompt(&c.tests.summary, &lines);
                let prompt = report::redact(&prompt, &self.redact_ctx());
                self.copy(&prompt);
                self.toast("Copied. Paste it into your AI chat, then load the fixed zip.");
            }
            if let Some(job) = only {
                self.recheck_jobs(vec![job]);
            }
            if pick {
                self.pick_zip();
            }
            if open {
                let _ = proc::xdg_open(&st.dir.display().to_string());
            }
            if recheck {
                self.recheck();
            }
            if report {
                self.open_bug_report();
            }
        }
        if !c.tests.tail.is_empty() {
            d.space(2.0);
            let mut copy = false;
            d.row(|r| {
                copy = r.add(
                    B::small("Copy output")
                        .icon(ui::icon::COPY)
                        .tip("Copies the result and output, with your name, folders and other private things hidden"),
                );
            });
            if copy {
                let text = format!("{}\n{}", c.tests.summary, c.tests.tail);
                self.copy(&report::redact(&text, &self.redact_ctx()));
                self.toast("Copied, with private things hidden.");
            }
            // Open by itself when something failed.
            let key: &'static str = if failed {
                "output-hidden"
            } else {
                "output-shown"
            };
            let open = if failed {
                !self.folds.contains(key)
            } else {
                self.folds.contains(key)
            };
            if d.fold("Output", "", open) {
                if self.folds.contains(key) {
                    self.folds.remove(key);
                } else {
                    self.folds.insert(key);
                }
            }
            if open {
                // The newest end of the output, so it stays a size you can read.
                let tail: Vec<&str> = c.tests.tail.lines().collect();
                let from = tail.len().saturating_sub(200);
                d.code(&tail[from..].join("\n"), "Check output");
            }
        }
    }

    /// What the secret scan found, with a way to say "that isn't one".
    fn secrets_block(&mut self, d: &mut Doc, c: &Checks) {
        if c.secrets.is_empty() {
            d.row(|r| {
                r.badge("No secrets found", doc::SUCCESS);
                if c.ignored_secrets > 0 {
                    r.muted(format!("({} marked not a secret)", c.ignored_secrets));
                }
                r.fill();
            });
            return;
        }
        let mut mark: Option<String> = None;
        d.banner(doc::ERROR, |d| {
            d.text(
                t(format!(
                    "{} possible secret{} in the files to push",
                    c.secrets.len(),
                    if c.secrets.len() == 1 { "" } else { "s" }
                ))
                .strong()
                .tone(doc::ERROR),
            );
            for h in &c.secrets {
                d.row(|r| {
                    r.text(t(format!("{}:{}", h.file, h.line)).mono());
                    r.muted(format!("{} {}", h.kind, h.masked));
                    r.fill();
                    if r.add(B::small("Not a secret").name(format!("Not a secret: {}:{}", h.file, h.line))) {
                        mark = Some(h.id.clone());
                    }
                });
            }
            d.text(t("Take it out of the project and load a new zip. If this key was ever pushed before, removing it isn't enough: revoke it and make a new one.").tone(doc::WARNING).small());
        });
        if let Some(id) = mark {
            let slug = self.session.slug.clone();
            let _ = ProjectsState::update(&self.paths, &slug, |p| p.not_secret.push(id.clone()));
            if let Some(c) = self.session.checks.as_mut().map(Arc::make_mut) {
                c.secrets.retain(|h| h.id != id);
                c.ignored_secrets += 1;
            }
        }
    }

    pub(super) fn completion_card(&mut self, d: &mut Doc, out: &PushOutcome) {
        let tone = if out.nothing_to_push {
            doc::MUTED
        } else {
            doc::SUCCESS
        };
        let mut open = false;
        let (owner, slug) = (self.session.owner.clone(), self.session.slug.clone());
        d.banner(tone, |d| {
            if out.nothing_to_push {
                d.text(t("No changes to push. GitHub already has this version.").strong());
            } else {
                let tag = out
                    .tag
                    .clone()
                    .map(|t| format!(" as {t}"))
                    .unwrap_or_default();
                d.text(
                    t(format!("Pushed {owner}/{slug}{tag}"))
                        .tone(doc::SUCCESS)
                        .heading(),
                );
            }
            if let Some(a) = &out.archived {
                d.text(muted(format!("Zip archived to {}", util::tilde(a))));
            }
            for w in &out.warnings {
                d.text(t(w).tone(doc::WARNING));
            }
            // GitHub and the next zip are in the bottom bar; only the folder
            // is here.
            d.row(|r| open = r.button_icon(ui::icon::FOLDER_OPEN, "Open folder"));
        });
        if open {
            let _ = proc::xdg_open(
                &self
                    .config
                    .workspace()
                    .join(&self.session.slug)
                    .display()
                    .to_string(),
            );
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

/// The jobs a check left to GitHub because they run in a container there,
/// from the result's "Skipped on this computer" list.
pub(super) fn container_only_jobs(tail: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in tail.lines() {
        let Some(rest) = l.trim_start().strip_prefix("- ") else {
            continue;
        };
        if !rest.contains("runs in a container on GitHub") {
            continue;
        }
        if let Some((job, _)) = rest.split_once(": ") {
            if !out.iter().any(|j| j == job) {
                out.push(job.to_string());
            }
        }
    }
    out
}

#[cfg(test)]
mod container_offer_tests {
    use super::container_only_jobs;

    /// The jobs come from a real check's result, so the wording the offer
    /// looks for can't drift from what the check writes.
    #[test]
    fn finds_the_jobs_github_runs_in_a_container() {
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  ubuntu:\n    name: Tests (Ubuntu)\n    runs-on: ubuntu-latest\n    steps:\n      - run: true\n  arch:\n    name: Tests (Arch)\n    runs-on: ubuntu-latest\n    container: archlinux:latest\n    steps:\n      - run: pacman -Syu --noconfirm\n      - run: true\n",
        )
        .unwrap();
        std::fs::write(d.path().join("main.py"), "print(1)\n").unwrap();
        let log = crate::logbook::Logger::new(None);
        let env = crate::preflight::TestEnv {
            timeout_secs: 60,
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            pass_env: false,
            log: &log,
            build_cache: None,
            match_github: true,
            exact: false,
            clean_home: true,
            github_fonts: false,
            sandbox: false,
            offline: false,
            only_jobs: Vec::new(),
            containers: false,
        };
        let r = crate::preflight::run_tests(d.path(), crate::detect::Stack::Python, &env);
        assert_eq!(
            container_only_jobs(&r.tail),
            vec!["Tests (Arch)"],
            "{}",
            r.tail
        );
        assert!(container_only_jobs("Passed: tests\n").is_empty());
    }
}
