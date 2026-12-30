// SPDX-License-Identifier: GPL-3.0-or-later
//! After a push: GitHub's build (its countdown, and how it ended) and a
//! release that wasn't finished. Also going back a version and signing in.
use super::stage::jobs_line;
use super::*;

/// Seconds as "3:48".
pub(super) fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn now_secs() -> i64 {
    chrono::Local::now().timestamp()
}

impl App {
    /// After a push: a release that wasn't finished, and GitHub's build.
    pub(super) fn after_push_cards(&mut self, d: &mut Doc) {
        // The tag is on GitHub but the release failed.
        if let Some(out) = self.session.outcome.clone() {
            if let (Some(why), Some(tag)) = (&out.release_failed, &out.tag) {
                self.release_failed_card(d, why, tag);
                d.space(8.0);
            }
        }
        let Some(w) = self.build.clone() else { return };
        if w.dismissed || !w.slug.eq_ignore_ascii_case(&self.session.slug) {
            return;
        }
        use crate::github::Build;
        match &w.status {
            None => self.building_card(d, &w, None),
            Some(Build::Running { url }) => self.building_card(d, &w, Some(url)),
            Some(Build::None) => {}
            Some(Build::Cancelled { url }) => self.build_cancelled_card(d, url),
            Some(Build::Lost { url, why }) => self.build_lost_card(d, url, why),
            Some(Build::Passed { url }) => self.build_passed_card(d, &w, url),
            Some(Build::Failed { url, step, log }) => self.build_failed_card(d, &w, url, step, log),
        }
        d.space(8.0);
    }

    /// Did GitHub's build of this push fail? (Still true once its card is
    /// closed.)
    pub(super) fn build_failed(&self) -> bool {
        self.session.outcome.is_some()
            && self.build.as_ref().is_some_and(|w| {
                w.slug.eq_ignore_ascii_case(&self.session.slug)
                    && matches!(w.status, Some(crate::github::Build::Failed { .. }))
            })
    }

    /// Does the project's own workflow publish the release?
    fn published_by_workflow(&self) -> bool {
        self.session
            .outcome
            .as_ref()
            .is_some_and(|o| o.release_by_workflow)
    }

    /// The tag is on GitHub without its release: finish it, or take the tag
    /// back.
    fn release_failed_card(&mut self, d: &mut Doc, why: &str, tag: &str) {
        let (owner, slug, beta) = (
            self.session.owner.clone(),
            self.session.slug.clone(),
            self.session.channel == Channel::Beta,
        );
        let confirming = self.confirm_remove_tag;
        let (mut remove, mut keep, mut ask) = (false, false, false);
        d.banner(doc::WARNING, |d| {
            d.text(
                t(format!(
                    "The tag {tag} is on GitHub, but the release wasn't created"
                ))
                .strong(),
            );
            d.text(muted(why.lines().next().unwrap_or("")).small());
            d.row(|r| {
                if confirming {
                    remove = r.add(B::danger(&format!("Remove {tag} from GitHub")));
                    keep = r.button("Keep it");
                } else {
                    ask = r.button_icon(ui::icon::TRASH, "Remove the tag…");
                }
            });
        });
        if remove {
            self.fix_release(false, owner, slug, tag.to_string(), beta);
        }
        if keep {
            self.confirm_remove_tag = false;
        }
        if ask {
            self.confirm_remove_tag = true;
        }
    }

    /// GitHub is building: the time left, and each job.
    fn building_card(&mut self, d: &mut Doc, w: &BuildWatch, url: Option<&String>) {
        let by_workflow = self.published_by_workflow();
        let title = match (&w.tag, by_workflow) {
            (Some(t), true) => format!("GitHub is building and publishing {t}"),
            (Some(t), false) => format!("GitHub is building {t}"),
            (None, _) => "GitHub is building this push".to_string(),
        };
        let progress = w.progress.clone().unwrap_or_default();
        let now = now_secs();
        let mut watch = false;
        d.card_active(true, |d| {
            d.heading(&title);
            build_time(d, &progress, now);
            d.row(|r| {
                r.text(muted("You'll get a desktop notification when it's done.").small());
                if url.is_some() {
                    watch = r.link("View the build");
                }
                r.fill();
            });
            build_jobs(d, &progress.jobs);
        });
        if watch {
            if let Some(u) = url {
                let _ = proc::xdg_open(u);
            }
        }
        self.repaint_after(std::time::Duration::from_secs(1));
    }

    /// Someone cancelled the build on GitHub.
    fn build_cancelled_card(&mut self, d: &mut Doc, url: &str) {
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
            let _ = proc::xdg_open(url);
        }
        if again {
            self.rewatch_build();
        }
    }

    /// StowLock stopped following the build without an answer.
    fn build_lost_card(&mut self, d: &mut Doc, url: &str, why: &str) {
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
            let _ = proc::xdg_open(url);
        }
        if again {
            self.rewatch_build();
        }
    }

    /// The build passed.
    fn build_passed_card(&mut self, d: &mut Doc, w: &BuildWatch, url: &str) {
        let by_workflow = self.published_by_workflow();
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
            let _ = proc::xdg_open(url);
        }
    }

    /// The build failed: where, what GitHub's log says, and what to do.
    pub(super) fn build_failed_card(
        &mut self,
        d: &mut Doc,
        w: &BuildWatch,
        url: &str,
        step: &str,
        log: &str,
    ) {
        let idle = self.busy.is_none();
        let rc = self.redact_ctx();
        let jobs = finished_jobs(w);
        let failed = jobs.iter().filter(|j| j.1 == Some(false)).count();
        let why = crate::cause::of("", log, failed.max(1));
        let confirming = self.confirm_remove_tag;
        let lines_open = !self.folds.contains("gh-log-hidden");
        // (A question that's been asked stays in sight.)
        let more_was = self.folds.contains("build-more");
        let mut more = more_was || confirming;
        let more_was = more;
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
                    match &why {
                        Some(why) => {
                            d.text(t(why).heading().tone(doc::ERROR));
                            d.text(muted(format!("GitHub's build failed at {step}")));
                        }
                        None => d.text(t(format!("GitHub's build failed at {step}")).strong().tone(doc::ERROR)),
                    }
                    jobs_line(d, &jobs);
                    if crate::github::looks_transient(log) {
                        d.text(t("This looks like a passing problem on GitHub's side (a download or network error), not your project. Re-run it first.").tone(doc::WARNING));
                    } else if w.local_passed {
                        d.text(muted("It passed here but failed on GitHub: GitHub runs on a different machine, often with newer tools.").small());
                    }
                    // What GitHub said, without opening the log.
                    let key = crate::logbook::key_lines(log, 12);
                    if !key.is_empty() {
                        toggle = d.fold("What GitHub's log says", "", lines_open);
                        if lines_open {
                            let text: Vec<String> = key.iter().map(|l| report::redact(l, &rc)).collect();
                            d.code(&text.join("\n"), "What GitHub's log says");
                        }
                    }
                    // (The bar has the fix: the prompt, or Re-run for GitHub's
                    // own hiccup. The other one is here.)
                    let hiccup = crate::github::looks_transient(log);
                    d.row_wrap(|r| {
                        if hiccup {
                            copy_ai = r.button_icon(ui::icon::COPY, "Copy fix prompt for AI");
                        } else {
                            rerun = r.add(
                                B::button("Re-run on GitHub")
                                    .icon(ui::icon::REFRESH)
                                    .enabled(idle)
                                    .tip("Re-runs only the failed jobs, then StowLock watches again"),
                            );
                        }
                        open_log = r.button_icon(ui::icon::EXTERNAL, "View the build");
                        if r.add(more_button(more)) {
                            more = !more;
                        }
                    });
                    if !more {
                        self.tries_list(d);
                        return;
                    }
                    // Taking the release down, with what it's for.
                    if let Some(tag) = w.tag.clone() {
                        d.space(4.0);
d.divider();
                        d.text(muted(format!(
                            "Shouldn't {tag} stay up? Take the release down, fix it and reuse the same version."
                        )));
                    }
                    d.row_wrap(|r| {
                        if let Some(tag) = w.tag.clone() {
                            if confirming {
                                delete = r.add(B::danger(&format!("Delete {tag} from GitHub")));
                                cancel = r.button("Cancel");
                            } else {
                                ask = r.add(B::danger("Delete release and tag…"));
                            }
                        }
                        keep = r.add(if w.tag.is_some() {
                            B::button("Keep it").tip("Leave the release up and close this")
                        } else {
                            B::button("Close this")
                        });
                        again = r.add(B::button("Check again").tip("If you re-ran it on GitHub yourself"));
                    });
                    self.tries_list(d);
                });
        if more != more_was {
            self.toggle_fold("build-more");
        }
        if toggle {
            if lines_open {
                self.folds.insert("gh-log-hidden");
            } else {
                self.folds.remove("gh-log-hidden");
            }
        }
        if copy_ai {
            self.copy_build_prompt(step, log);
        }
        if rerun {
            self.rerun_build(url.to_string());
        }
        if open_log {
            let _ = proc::xdg_open(url);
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

    /// GitHub's failed build, with a request to fix it, on the clipboard.
    pub(super) fn copy_build_prompt(&mut self, step: &str, log: &str) {
        let prompt = build_fix_prompt(step, log);
        self.copy(&report::redact(&prompt, &self.redact_ctx()));
        self.toast("Copied. Paste it into your AI chat, then load the fixed zip.");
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

/// The ring with the time left (or the steps done), and what that goes by.
fn build_time(d: &mut Doc, progress: &crate::github::BuildProgress, now: i64) {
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
        .map(|t| match (now - t).max(0) / 60 {
            0 => "Started just now. ".to_string(),
            m => format!("Started {m} min ago. "),
        })
        .unwrap_or_default();
    let steps = progress
        .step_fraction()
        .map(|f| format!(" ({}% of the steps are done)", (f * 100.0) as u32))
        .unwrap_or_default();
    let basis = match progress.typical_secs {
                        Some(t) if overdue => format!("Longer than this project's usual {} min, so the time left goes by the steps finished{steps}: a rough guess.", ((t + 30) / 60).max(1)),
                        Some(t) => format!("Recent builds took about {} min: a good guess, not a promise (GitHub sometimes queues a build first).", ((t + 30) / 60).max(1)),
                        None => "No earlier build to go by yet, so this shows the steps instead of a time.".to_string(),
                    };
    // Its words change as the build goes: room for two
    // lines kept, so the jobs below stay put.
    d.text(muted(format!("{started}{basis}")).small().lines(2));
}

/// How a job on GitHub is doing, in words (its light alone doesn't say).
fn job_words(j: &crate::github::JobProgress) -> String {
    let steps = |what: &str| match j.steps {
        0 => what.to_string(),
        n => format!("{what} · {}", util::count(n, "step")),
    };
    match (j.status.as_str(), j.conclusion.as_str()) {
        ("completed", "success") => steps("Passed"),
        ("completed", "skipped") => "Skipped".into(),
        ("completed", "cancelled") => "Cancelled".into(),
        ("completed", "timed_out") => "Failed · it ran out of time".into(),
        ("completed", _) => "Failed".into(),
        ("in_progress", _) if j.steps > 0 => {
            let at = format!(
                "Running · step {} of {}",
                (j.done + 1).min(j.steps),
                j.steps
            );
            match j.current.trim() {
                "" => at,
                now => format!("{at} · {now}"),
            }
        }
        ("in_progress", _) => "Running".into(),
        _ => "Waiting".into(),
    }
}

/// A lane for each of the build's jobs.
/// GitHub's jobs and whether each passed (None: skipped or cut short).
pub(super) fn finished_jobs(w: &BuildWatch) -> Vec<(String, Option<bool>)> {
    let went = |j: &crate::github::JobProgress| match j.conclusion.as_str() {
        "success" => Some(true),
        "failure" | "timed_out" => Some(false),
        _ => None,
    };
    w.progress
        .iter()
        .flat_map(|p| &p.jobs)
        .map(|j| (j.name.clone(), went(j)))
        .collect()
}

fn build_jobs(d: &mut Doc, jobs: &[crate::github::JobProgress]) {
    // Before GitHub lists its jobs: a lane where the first
    // one will be, the same height.
    if jobs.is_empty() {
        d.lane(
            "GitHub",
            "Waiting for GitHub to start…",
            ui::Lane::Waiting.state(),
            "",
            0.0,
        );
        d.space(4.0);
    }
    for j in jobs {
        let lane = match (j.status.as_str(), j.conclusion.as_str()) {
            ("completed", "success") => ui::Lane::Passed,
            ("completed", "skipped") => ui::Lane::GitHubOnly,
            ("completed", _) => ui::Lane::Failed,
            ("in_progress", _) => ui::Lane::Running,
            _ => ui::Lane::Waiting,
        };
        let detail = job_words(j);
        let frac = if j.steps > 0 {
            j.done as f32 / j.steps as f32
        } else {
            0.0
        };
        d.lane(&j.name, &detail, lane.state(), "", frac);
        d.space(4.0);
    }
}

/// What isn't needed most of the time, one click away.
pub(super) fn more_button(open: bool) -> B {
    B::button(if open { "Less" } else { "More" })
}

/// What Copy fix prompt for AI copies (before private things are hidden).
fn build_fix_prompt(step: &str, log: &str) -> String {
    let said: String = crate::logbook::key_lines(log, 40)
        .iter()
        .map(|l| format!("  {l}\n"))
        .collect();
    let said = if said.is_empty() {
        String::new()
    } else {
        format!("What GitHub's log says:\n{said}")
    };
    format!(
        "My project built and passed its tests on my computer, but GitHub's build failed at: {step}\n\n{said}{}",
        report::PLEASE_FIX
    )
}

#[cfg(test)]
mod tests {
    use super::job_words;
    use crate::github::JobProgress;

    #[test]
    fn jobs_say_how_they_are_doing() {
        let say = |status: &str, conclusion: &str, steps| {
            job_words(&JobProgress {
                name: "test".into(),
                status: status.into(),
                conclusion: conclusion.into(),
                done: 3,
                steps,
                current: "cargo test".into(),
            })
        };
        assert_eq!(say("completed", "success", 1), "Passed · 1 step");
        assert_eq!(say("completed", "failure", 9), "Failed");
        assert_eq!(say("completed", "cancelled", 9), "Cancelled");
        assert_eq!(
            say("in_progress", "", 9),
            "Running · step 4 of 9 · cargo test"
        );
        assert_eq!(say("queued", "", 0), "Waiting");
    }

    /// StowLock's own beta.22: Arch's makepkg says which package is missing
    /// on a line of its own, and the prompt left it out.
    #[test]
    fn the_fix_prompt_names_a_missing_package() {
        let line = |m: &str| format!("Arch\tBuild the package\t2026-12-29T19:08:05.8181329Z {m}");
        let log = [
            "==> Making package: app 1-1",
            "==> Checking runtime dependencies...",
            "==> Missing dependencies:",
            "  -> gcc-libs",
            "  -> other>=2",
            "==> Checking buildtime dependencies...",
            "==> ERROR: Could not resolve all dependencies.",
            "##[error]Process completed with exit code 8.",
        ]
        .map(line)
        .join("\n");
        let p = super::build_fix_prompt("Arch (Build the package)", &log);
        for want in [
            "-> gcc-libs",
            "-> other>=2",
            "Could not resolve",
            "as a zip",
        ] {
            assert!(p.contains(want), "{want}: {p}");
        }
        // Only the messages, and nothing about StowLock's own checks failing.
        assert!(!p.contains("2026-12-29T"), "{p}");
        assert!(!p.contains("before pushing"), "{p}");
        let apt = line("E: Unable to locate package libfoo-dev");
        assert!(super::build_fix_prompt("x", &apt).contains("libfoo-dev"));
    }
}
