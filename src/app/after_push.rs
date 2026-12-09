// SPDX-License-Identifier: GPL-3.0-or-later
//! The App's after push code (part of the StowLock window).
use super::*;

/// Seconds as "3:48".
pub(super) fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn now_secs() -> i64 {
    chrono::Local::now().timestamp()
}

impl App {
    /// "3:48" while GitHub builds the last push, when there's a history to
    /// estimate from (for the sidebar).
    pub(super) fn build_countdown(&self) -> Option<String> {
        let w = self.build.as_ref()?;
        if w.dismissed || !matches!(w.status, None | Some(crate::github::Build::Running { .. })) {
            return None;
        }
        let left = w.progress.as_ref()?.secs_left(now_secs())?;
        Some(if left == 0 {
            "soon".into()
        } else {
            clock(left)
        })
    }

    /// The GitHub build card (and the failed-release card) after a push.
    pub(super) fn after_push_cards(&mut self, d: &mut Doc) {
        // The tag is on GitHub but the release failed.
        if let Some(out) = self.session.outcome.clone() {
            if let (Some(why), Some(tag)) = (out.release_failed.clone(), out.tag.clone()) {
                let (owner, slug, beta) = (
                    self.session.owner.clone(),
                    self.session.slug.clone(),
                    self.session.channel == Channel::Beta,
                );
                let idle = self.busy.is_none();
                let confirming = self.confirm_remove_tag;
                let (mut finish, mut remove, mut keep, mut ask) = (false, false, false, false);
                d.banner(doc::WARNING, |d| {
                    d.text(
                        t(format!(
                            "The tag {tag} is on GitHub, but the release wasn't created"
                        ))
                        .strong(),
                    );
                    d.text(muted(why.lines().next().unwrap_or("")).small());
                    d.row(|r| {
                        finish = r.primary("Finish the release", idle);
                        if confirming {
                            remove = r.add(B::danger(&format!("Remove {tag} from GitHub")));
                            keep = r.button("Keep it");
                        } else {
                            ask = r.button_icon(ui::icon::TRASH, "Remove the tag…");
                        }
                    });
                });
                if finish {
                    self.fix_release(true, owner.clone(), slug.clone(), tag.clone(), beta);
                }
                if remove {
                    self.fix_release(false, owner, slug, tag, beta);
                }
                if keep {
                    self.confirm_remove_tag = false;
                }
                if ask {
                    self.confirm_remove_tag = true;
                }
                d.space(8.0);
            }
        }
        let Some(w) = self.build.clone() else { return };
        if w.dismissed || !w.slug.eq_ignore_ascii_case(&self.session.slug) {
            return;
        }
        use crate::github::Build;
        let by_workflow = self
            .session
            .outcome
            .as_ref()
            .is_some_and(|o| o.release_by_workflow);
        match &w.status {
            None | Some(Build::Running { .. }) => {
                let title = match (&w.tag, by_workflow) {
                    (Some(t), true) => format!("GitHub is building and publishing {t}"),
                    (Some(t), false) => format!("GitHub is building {t}"),
                    (None, _) => "GitHub is building this push".to_string(),
                };
                let url = match &w.status {
                    Some(Build::Running { url }) => Some(url.clone()),
                    _ => None,
                };
                let progress = w.progress.clone().unwrap_or_default();
                let now = now_secs();
                let mut watch = false;
                d.card_active(true, |d| {
                    d.heading(&title);
                    let left = progress.secs_left(now);
                    let overdue = progress.overdue(now);
                    let (big, small) = match left {
                        Some(0) => ("soon".to_string(), "any moment".to_string()),
                        Some(s) if overdue => (clock(s), "left, maybe".to_string()),
                        Some(s) => (clock(s), "left, about".to_string()),
                        None => (
                            format!("{}%", (progress.fraction(now) * 100.0) as u32),
                            "of the steps".to_string(),
                        ),
                    };
                    let head = match (left, progress.started) {
                        (Some(s), _) if s > 0 => {
                            let at = chrono::Local::now() + chrono::Duration::seconds(s as i64);
                            format!("Ready around {}", crate::clock::hm(&at))
                        }
                        _ => "Building on GitHub".to_string(),
                    };
                    d.row(|r| {
                        r.ring(progress.fraction(now), &big, &small, doc::INFO);
                        r.text(t(head).heading());
                    });
                    let started = progress
                        .started
                        .map(|t| format!("Started {} min ago. ", ((now - t).max(0)) / 60))
                        .unwrap_or_default();
                    let steps = progress
                        .step_fraction()
                        .map(|f| format!(" ({}% of the steps are done)", (f * 100.0) as u32))
                        .unwrap_or_default();
                    let basis = match progress.typical_secs {
                        Some(t) if overdue => format!("Longer than this project's usual {} min, so the time left goes by the steps finished{steps}: a rough guess.", (t + 30) / 60),
                        Some(t) => format!("Recent builds took about {} min: a good guess, not a promise (GitHub sometimes queues a build first).", (t + 30) / 60),
                        None => "No earlier build to go by yet, so this shows the steps instead of a time.".to_string(),
                    };
                    // Its words change as the build goes: room for two
                    // lines kept, so the jobs below stay put.
                    d.text(muted(format!("{started}{basis}")).small().lines(2));
                    d.row(|r| {
                        r.text(muted("You'll get a desktop notification when it's done.").small());
                        if url.is_some() {
                            watch = r.link("Watch the build");
                        }
                        r.fill();
                    });
                    // Before GitHub lists its jobs: a lane where the first
                    // one will be, the same height.
                    if progress.jobs.is_empty() {
                        d.lane("GitHub", "Waiting for GitHub to start…", ui::Lane::Waiting.state(), "", 0.0);
                        d.space(4.0);
                    }
                    for j in &progress.jobs {
                        let lane = match (j.status.as_str(), j.conclusion.as_str()) {
                            ("completed", "success") => ui::Lane::Passed,
                            ("completed", "skipped") => ui::Lane::GitHubOnly,
                            ("completed", _) => ui::Lane::Failed,
                            ("in_progress", _) => ui::Lane::Running,
                            _ => ui::Lane::Waiting,
                        };
                        let detail = if lane == ui::Lane::Running && j.steps > 0 {
                            format!("Step {} of {} · {}", (j.done + 1).min(j.steps), j.steps, j.current)
                        } else if j.steps > 0 {
                            format!("{} steps", j.steps)
                        } else {
                            String::new()
                        };
                        let frac = if j.steps > 0 { j.done as f32 / j.steps as f32 } else { 0.0 };
                        d.lane(&j.name, &detail, lane.state(), "", frac);
                        d.space(4.0);
                    }
                });
                if watch {
                    if let Some(u) = &url {
                        let _ = proc::xdg_open(u);
                    }
                }
                self.repaint_after(std::time::Duration::from_secs(1));
            }
            Some(Build::None) => {}
            Some(Build::Cancelled { url }) => {
                let url = url.clone();
                let (mut view, mut again) = (false, false);
                d.banner(doc::WARNING, |d| {
                    d.row(|r| {
                        r.icon(ui::icon::CIRCLE_ALERT, doc::WARNING);
                        r.text("GitHub's build was cancelled");
                        r.fill();
                        view = r.link("View the build");
                        again = r.button("Check again");
                    });
                    d.text(muted(
                        "It didn't finish, so nothing is known about whether it would pass. \
                         Re-run it on GitHub, or push again.",
                    ));
                });
                if view {
                    let _ = proc::xdg_open(&url);
                }
                if again {
                    self.rewatch_build();
                }
            }
            Some(Build::Lost { url, why }) => {
                let (url, why) = (url.clone(), why.clone());
                let (mut view, mut again) = (false, false);
                d.banner(doc::INFO, |d| {
                    d.row(|r| {
                        r.icon(ui::icon::INFO, doc::INFO);
                        r.text("No longer following GitHub's build");
                        r.fill();
                        if !url.is_empty() {
                            view = r.link("View the build");
                        }
                        again = r.button("Check again");
                    });
                    d.text(muted(format!(
                        "StowLock stopped asking because {why}. It may have finished: \
                         Check again asks GitHub now."
                    )));
                });
                if view {
                    let _ = proc::xdg_open(&url);
                }
                if again {
                    self.rewatch_build();
                }
            }
            Some(Build::Passed { url }) => {
                let url = url.clone();
                let mut view = false;
                d.banner(doc::SUCCESS, |d| {
                    d.row(|r| {
                        r.icon(ui::icon::CIRCLE_CHECK, doc::SUCCESS);
                        r.text(match (&w.tag, by_workflow) {
                            (Some(t), true) => format!("Built and published {t} on GitHub"),
                            (Some(_), false) => "Built on GitHub: the release is ready".to_string(),
                            (None, _) => "Built on GitHub".to_string(),
                        });
                        view = r.link("View the build");
                        r.fill();
                    });
                });
                if view {
                    let _ = proc::xdg_open(&url);
                }
            }
            Some(Build::Failed { url, step, log }) => {
                let (url, step, log) = (url.clone(), step.clone(), log.clone());
                let idle = self.busy.is_none();
                let rc = self.redact_ctx();
                let confirming = self.confirm_remove_tag;
                let lines_open = !self.folds.contains("gh-log-hidden");
                let (
                    mut copy_ai,
                    mut rerun,
                    mut open_log,
                    mut again,
                    mut delete,
                    mut cancel,
                    mut ask,
                    mut keep,
                    mut toggle,
                ) = (
                    false, false, false, false, false, false, false, false, false,
                );
                d.banner(doc::ERROR, |d| {
                    d.text(t(format!("GitHub's build failed at {step}")).strong().tone(doc::ERROR));
                    if crate::github::looks_transient(&log) {
                        d.text(t("This looks like a passing problem on GitHub's side (a download or network error), not your project. Re-run it first.").tone(doc::WARNING));
                    } else if w.local_passed {
                        d.text(muted("It passed here but failed on GitHub: GitHub runs on a different machine, often with newer tools.").small());
                    }
                    // What GitHub said, without opening the log.
                    let key = crate::logbook::key_lines(&log, 12);
                    if !key.is_empty() {
                        toggle = d.fold("What GitHub's log says", "", lines_open);
                        if lines_open {
                            let text: Vec<String> = key.iter().map(|l| report::redact(l, &rc)).collect();
                            d.code(&text.join("\n"), "What GitHub's log says");
                        }
                    }
                    // The fix first: Copy for AI, then Re-run and the log.
                    d.row_wrap(|r| {
                        copy_ai = r.add(B::primary("Copy fix prompt for AI").icon(ui::icon::COPY));
                        rerun = r.add(
                            B::button("Re-run on GitHub")
                                .icon(ui::icon::REFRESH)
                                .enabled(idle)
                                .tip("Re-runs only the failed jobs, then StowLock watches again"),
                        );
                        open_log = r.button_icon(ui::icon::EXTERNAL, "Open the build log");
                        again = r.add(B::link("Check again").tip("If you re-ran it on GitHub yourself"));
                    });
                    // Taking the release down: set apart, below a line, with
                    // what it's for.
                    d.space(6.0);
                    d.divider();
                    if let Some(tag) = w.tag.clone() {
                        d.text(muted(format!(
                            "Shouldn't {tag} stay up? Take the release down, fix it and reuse the same version."
                        )));
                    }
                    d.row(|r| {
                        if let Some(tag) = w.tag.clone() {
                            if confirming {
                                delete = r.add(B::danger(&format!("Delete {tag} from GitHub")));
                                cancel = r.small("Cancel");
                            } else {
                                ask = r.add(B::danger("Delete release and tag…"));
                            }
                        }
                        keep = r.add(B::small("Keep it").tip("Leave the release up and close this"));
                    });
                });
                if toggle {
                    if lines_open {
                        self.folds.insert("gh-log-hidden");
                    } else {
                        self.folds.remove("gh-log-hidden");
                    }
                }
                if copy_ai {
                    let lines: Vec<String> = log.lines().map(|l| l.to_string()).collect();
                    let prompt = format!(
                        "My project built and passed its tests on my computer, but GitHub's build failed at: {step}\n\n{}",
                        report::project_fix_prompt("GitHub Actions build failed", &lines)
                    );
                    self.copy(&report::redact(&prompt, &rc));
                    self.toast("Copied. Paste it into your AI chat, then load the fixed zip.");
                }
                if rerun {
                    self.rerun_build(url.clone());
                }
                if open_log {
                    let _ = proc::xdg_open(&url);
                }
                if again {
                    self.rewatch_build();
                }
                if delete {
                    if let Some(tag) = w.tag.clone() {
                        self.fix_release(false, w.owner.clone(), w.slug.clone(), tag, false);
                    }
                }
                if cancel {
                    self.confirm_remove_tag = false;
                }
                if ask {
                    self.confirm_remove_tag = true;
                }
                if keep {
                    self.confirm_remove_tag = false;
                    if let Some(b) = self.build.as_mut() {
                        b.dismissed = true;
                    }
                }
            }
        }
        d.space(8.0);
    }

    pub(super) fn start_rollback(&mut self) {
        let paths = self.paths.clone();
        let log = self.log.clone();
        self.spawn_bg(move || {
            Msg::RolledBack(
                std::env::current_exe()
                    .map_err(|e| e.to_string())
                    .and_then(|exe| updater::rollback(&paths, &exe, &log)),
            )
        });
    }

    pub(super) fn start_sign_in(&mut self) {
        self.signin = SignInUi {
            active: true,
            cancel: Arc::new(AtomicBool::new(false)),
            ..Default::default()
        };
        let (etx, erx) = channel::<SignInEvent>();
        let cancel = self.signin.cancel.clone();
        let ctx = self.waker.clone();
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || auth::sign_in(etx, cancel, move || ctx.wake()));
        std::thread::spawn(move || {
            while let Ok(ev) = erx.recv() {
                Self::send(&tx, &ctx2, Msg::SignIn(ev));
            }
        });
    }
}
