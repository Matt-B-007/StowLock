// SPDX-License-Identifier: GPL-3.0-or-later
//! The results: the checks' results card, running container jobs here,
//! secrets found, and what happened after a push.
use super::*;

fn copy_output_button() -> B {
    B::button("Copy output").icon(ui::icon::COPY).tip(
        "Copies the result and output, with your name, folders and other private things hidden",
    )
}

/// "✓ Ubuntu   ✓ Fedora   ✗ Arch": every job with a tick or a cross (a
/// circle for one that didn't run). One job alone needs no line.
pub(in crate::app) fn jobs_line(d: &mut Doc, jobs: &[(String, Option<bool>)]) {
    if jobs.len() < 2 {
        return;
    }
    // What failed first: with many jobs it's the part that matters.
    let mut jobs = jobs.to_vec();
    jobs.sort_by_key(|j| j.1 != Some(false));
    let hidden = jobs.len().saturating_sub(8);
    d.row_wrap(|r| {
        for (name, went) in jobs.iter().take(8) {
            let (icon, tone) = match went {
                Some(true) => (ui::icon::CHECK, doc::SUCCESS),
                Some(false) => (ui::icon::X, doc::ERROR),
                None => (ui::icon::CIRCLE, doc::MUTED),
            };
            r.icon(icon, tone);
            // (Room before the next one's icon.)
            r.text(t(format!("{name}\u{a0}\u{a0}")).small().tone(tone));
        }
        if hidden > 0 {
            r.text(muted(format!("and {hidden} more")).small());
        }
    });
}

impl App {
    pub(in crate::app) fn results_card(&mut self, d: &mut Doc) {
        // Before staging: only what's running, if anything.
        let Some(st) = self.session.stage.clone() else {
            // (Before that, the bar at the bottom says what the button does.)
            if let Some(b) = self.busy.clone() {
                d.card_active(true, |d| {
                    d.row(|r| {
                        r.spinner();
                        r.text(b.as_str());
                    });
                });
            }
            return;
        };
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
                            // Always the same height, output or not, so what's
                            // below it stays put.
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
                                for i in lines.len()..proc::LIVE_LINES {
                                    let what = if i == 0 { "Waiting for output…" } else { " " };
                                    d.text(t(what).mono().small().muted());
                                }
                            });
                            me.repaint_after(Duration::from_millis(500));
                        }
                    }
                    Some(c) => me.check_results(d, &st, &c),
                }
            };
            d.card_active(working, |d| group(self, d));
        }
        // Unpacked is one line, unless a file needs your attention.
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
        let nothing = quiet && unpacked_sum.is_empty();
        if !nothing && !self.fold_section(d, "unpacked", "Unpacked", &unpacked_sum, quiet) {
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
        if self.session.outcome.is_some() {
            return;
        }
        // ---- try it
        if self.fold_section(
            d,
            "try",
            "Try it first",
            "Run the project, open its folder or editor, or check again",
            true,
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
    pub(in crate::app) fn container_offer(&mut self, d: &mut Doc, c: &Checks, own_card: bool) {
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
    pub(in crate::app) fn run_containers_here(&mut self, jobs: Vec<String>) {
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

    pub(in crate::app) fn check_results(&mut self, d: &mut Doc, st: &StageResult, c: &Checks) {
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
            // Why, in plain words, when the output says so; otherwise what
            // failed. And where.
            let jobs = crate::preflight::failed_jobs(&c.tests.tail);
            let place = match jobs.len() {
                0 => String::new(),
                1 => format!(" in the {} job", jobs[0]),
                _ => format!(" in {}", jobs.join(" and ")),
            };
            match crate::cause::of(&c.tests.summary, &c.tests.tail, jobs.len()) {
                Some(why) => {
                    d.text(t(why).heading());
                    if !place.is_empty() {
                        d.text(muted(format!("Failed{place}")));
                    }
                }
                None => {
                    let tests = crate::preflight::failed_tests(&c.tests.tail)
                        .len()
                        .max(crate::cause::failed_count(&c.tests.summary));
                    let what = match tests {
                        0 => "A check failed".to_string(),
                        n => format!("{} failed", util::count(n, "test")),
                    };
                    d.text(t(format!("{what}{place}")).heading());
                }
            }
            // Each job on its own: which passed, which didn't.
            let each: Vec<(String, Option<bool>)> = crate::cause::jobs_in(&c.tests.summary)
                .into_iter()
                .map(|(n, how)| {
                    let went = match how.as_str() {
                        "failed" => Some(false),
                        h if h.starts_with("passed") => Some(true),
                        _ => None,
                    };
                    (n, went)
                })
                .collect();
            jobs_line(d, &each);
        }
        // (The headline above says it when they failed.)
        if !failed {
            d.row(|r| {
                r.badge(txt, tone);
                r.fill();
            });
        }
        // On its own line: a long job name in it wraps inside the card.
        let summary = if stopped {
            "You stopped the checks before they finished. Nothing was pushed.".to_string()
        } else {
            // The badge above already says Passed or Skipped.
            format!(
                "{} · {}",
                if failed {
                    crate::cause::without_jobs(crate::preflight::summary_detail(&c.tests.summary))
                } else {
                    crate::preflight::summary_detail(&c.tests.summary).to_string()
                },
                crate::clock::took(c.tests.duration.as_millis())
            )
        };
        d.text(muted(summary));
        if c.partial {
            d.banner(doc::WARNING, |d| {
                d.text("Only the failed job was re-checked. Run the full check before pushing.");
            });
        }
        // Anything secret-looking comes before the advice: it blocks the push
        // whatever the tests say.
        d.space(4.0);
        // (A passing check folds away: then it's at the top of the page.)
        // (When a check failed, "no secrets" isn't the news.)
        if (c.secrets.is_empty() && !failed) || (!c.secrets.is_empty() && !self.checks_passed()) {
            self.secrets_block(d, c);
        }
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
                    go = r.add(B::button(&label).enabled(can).tip("Into StowLock's own tools folder: no password, nothing system-wide. Then the checks run again."));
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
            // (The bar has Re-check without the sandbox.)
            let ov = &mut self.session.override_tests;
            d.banner(doc::WARNING, |d| {
                d.text(t("StowLock's sandbox blocked this, not your project").strong());
                d.text("A step tried to write somewhere the sandbox keeps read-only. GitHub's machine allows that, so it will most likely pass there. There's nothing to fix in the project.");
                d.text(muted("Re-check without the sandbox runs the checks once without it. The setting stays on.").small());
                d.row(|r| {
                    r.tick(ov, "Push anyway: it's the sandbox, not the project");
                });
            });
        } else if failed || stopped {
            // Safer choices first; pushing anyway comes last.
            let (mut pick, mut recheck, mut report, mut open) = (false, false, false, false);
            let (mut copy_output, mut more) = (false, self.folds.contains("failed-more"));
            let more_was = more;
            let has_output = !c.tests.tail.is_empty();
            let mut only: Option<String> = None;
            let machine = c.tests.summary.contains(crate::preflight::MACHINE_SPECIFIC);
            let time_limit = c.tests.summary.contains(crate::preflight::TIME_LIMIT);
            let limit = self.config.test_timeout_secs;
            let jobs = crate::preflight::failed_jobs(&c.tests.tail);
            let several = c.tests.summary.contains(" · jobs: ") || c.partial;
            let idle = self.busy.is_none();
            let ov = &mut self.session.override_tests;
            d.banner(doc::WARNING, |d| {
                d.text(t("What to do next").strong());
                if stopped {
                    d.text("Run the checks again when you're ready.");
                    d.row(|r| {
                        open |= r.button_icon(ui::icon::FOLDER_OPEN, "Open folder");
                    });
                    d.row(|r| {
                        r.tick(ov, "Push without the checks: I know it's safe");
                    });
                    return;
                }
                // Stopped at StowLock's time limit: nothing failed, so there's
                // nothing for an AI to fix; more time is the answer.
                if time_limit {
                    d.text(crate::preflight::time_limit_hint(limit));
                    d.text(muted("Allowing more time doubles Settings › Checks › Advanced › Test time limit (up to 6 hours, as on GitHub).").small());
                    d.row_wrap(|r| {
                        open |= r.button_icon(ui::icon::FOLDER_OPEN, "Open folder");
                    });
                    d.row(|r| {
                        r.tick(ov, "Push anyway: it only ran out of time here");
                    });
                    return;
                }
                if machine {
                    d.text(t("These failures look specific to this computer, not the project: they mention a running program or your home folder. They'll likely pass on GitHub. Quit the running copy and Re-check, or push anyway.").tone(doc::WARNING));
                }
                d.text("Press Copy for AI (below), paste it into your AI chat, and load the fixed zip it gives you. Or fix it in the folder yourself, then Re-check.");
                d.row_wrap(|r| {
                    pick |= r.button_icon(ui::icon::UPLOAD, "Load a fixed zip…");
                    recheck |= r.button_icon(ui::icon::REFRESH, "Re-check");
                    if r.add(after_push::more_button(more)) {
                        more = !more;
                    }
                });
                if more {
                    d.row_wrap(|r| {
                        // Re-check only what failed: quicker while fixing.
                        for job in jobs.iter().filter(|_| several && idle) {
                            if r.add(
                                B::button(&format!("Re-check \"{job}\" only"))
                                    .icon(ui::icon::REFRESH)
                                    .tip("Runs just this job again: quicker while you fix it. The full check runs before you push."),
                            ) {
                                only = Some(job.clone());
                            }
                        }
                        open |= r.button_icon(ui::icon::FOLDER_OPEN, "Open folder");
                        if has_output {
                            copy_output = r.add(copy_output_button());
                        }
                        report |= r.add(
                            B::button("Bug report")
                                .icon(ui::icon::BUG)
                                .tip("If it looks like StowLock's fault"),
                        );
                    });
                }
                // Pushing anyway is out of the way, unless it's the advice
                // or already ticked.
                if more || machine || *ov {
                    d.row(|r| {
                        r.tick(ov, "Push anyway: I know why the checks fail and it's safe");
                    });
                }
            });
            if more != more_was {
                self.toggle_fold("failed-more");
            }
            if copy_output {
                self.copy_check_output(c);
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
        if failed {
            self.tries_list(d);
        }
        if !c.tests.tail.is_empty() {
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
                self.toggle_fold(key);
            }
            if open {
                // The newest end of the output, so it stays a size you can read.
                let tail: Vec<&str> = c.tests.tail.lines().collect();
                let from = tail.len().saturating_sub(200);
                d.code(&tail[from..].join("\n"), "Check output");
                // (Under More when a check failed.)
                let mut copy = false;
                if !failed {
                    d.row(|r| copy = r.add(copy_output_button()));
                }
                if copy {
                    self.copy_check_output(c);
                }
            }
        }
    }

    /// The project's last tries, newest first, so you can see the problems
    /// go down. One try alone says nothing the page doesn't.
    pub(in crate::app) fn tries_list(&mut self, d: &mut Doc) {
        const SHOWN: usize = 4;
        let tries: Vec<crate::tries::Try> = self
            .tries
            .of(&self.session.slug)
            .iter()
            .rev()
            .cloned()
            .collect();
        if tries.len() < 2 {
            return;
        }
        let all = self.folds.contains("tries-all");
        let n = if all { tries.len() } else { SHOWN };
        let mut toggle = false;
        d.space(4.0);
        d.inset(|d| {
            d.heading("Tries");
            for (i, x) in tries.iter().take(n).enumerate() {
                d.row(|r| {
                    let when = x.when();
                    r.text(
                        t(if i == 0 {
                            format!("Now · {when}")
                        } else {
                            when
                        })
                        .small(),
                    );
                    let mut about = Vec::new();
                    about.extend(x.tag.clone());
                    if x.build.is_some() {
                        about.push("on GitHub".to_string());
                    }
                    if x.partial {
                        about.push("one job only".to_string());
                    }
                    r.text(muted(about.join(" · ")).small().elide());
                    r.fill();
                    let tone = if x.problems == 0 {
                        doc::SUCCESS
                    } else {
                        doc::ERROR
                    };
                    let mut result = t(x.result()).small().tone(tone);
                    if let Some(why) = &x.why {
                        result = result.tip(why.clone());
                    }
                    r.text(result);
                });
            }
            if tries.len() > SHOWN {
                d.row(|r| {
                    let label = if all {
                        "Show fewer".to_string()
                    } else {
                        format!("Show all {}", tries.len())
                    };
                    toggle = r.add(B::link(&label).flush());
                    r.fill();
                });
            }
        });
        if toggle {
            self.toggle_fold("tries-all");
        }
    }

    fn copy_check_output(&mut self, c: &Checks) {
        let text = format!("{}\n{}", c.tests.summary, c.tests.tail);
        self.copy(&report::redact(&text, &self.redact_ctx()));
        self.toast("Copied, with private things hidden.");
    }

    pub(in crate::app) fn toggle_fold(&mut self, key: &'static str) {
        if !self.folds.remove(key) {
            self.folds.insert(key);
        }
    }

    /// The failed checks, with a request to fix them, on the clipboard.
    pub(in crate::app) fn copy_checks_for_ai(&mut self) {
        let Some(c) = self.session.checks.clone() else {
            return;
        };
        let lines: Vec<String> = c.tests.tail.lines().map(str::to_string).collect();
        let prompt = report::project_fix_prompt(&c.tests.summary, &lines);
        self.copy(&report::redact(&prompt, &self.redact_ctx()));
        self.toast("Copied. Paste it into your AI chat, then load the fixed zip.");
    }

    /// What the secret scan found, with a way to say "that isn't one".
    pub(in crate::app) fn secrets_block(&mut self, d: &mut Doc, c: &Checks) {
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
        let idle = self.busy.is_none();
        let (mut open, mut recheck) = (false, false);
        d.banner(doc::ERROR, |d| {
            d.text(
                t(format!(
                    "{} in the files to push",
 util::count(c.secrets.len(), "possible secret")
                ))
                .heading()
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
            d.text("Real? Take it out of the project, then load the fixed zip (or fix it in the folder and Re-check). Not real, like an example? Mark it Not a secret.");
            d.text(t("If this key was ever pushed before, removing it isn't enough: revoke it and make a new one.").tone(doc::WARNING).small());
            d.row_wrap(|r| {
                open = r.button_icon(ui::icon::FOLDER_OPEN, "Open folder");
                recheck = r.button_enabled(idle, ui::icon::REFRESH, "Re-check");
            });
        });
        if open {
            if let Some(st) = &self.session.stage {
                let _ = proc::xdg_open(&st.dir.display().to_string());
            }
        }
        if recheck {
            self.recheck();
        }
        if let Some(id) = mark {
            let slug = self.session.slug.clone();
            let _ = ProjectsState::update(&self.paths, &slug, |p| p.not_secret.push(id.clone()));
            if let Some(c) = self.session.checks.as_mut().map(Arc::make_mut) {
                c.secrets.retain(|h| h.id != id);
                c.ignored_secrets += 1;
            }
        }
    }

    pub(in crate::app) fn completion_card(&mut self, d: &mut Doc, out: &PushOutcome) {
        // Green only when all of it went well.
        let trouble = self.build_failed() || self.release_unfinished();
        let tone = if out.nothing_to_push || trouble {
            doc::MUTED
        } else {
            doc::SUCCESS
        };
        let mut open = false;
        let mut alerts = false;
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
                        .tone(if trouble { "" } else { doc::SUCCESS })
                        .heading(),
                );
            }
            if let Some(a) = &out.archived {
                d.text(muted(format!("Zip archived to {}", util::tilde(a))));
            }
            for w in &out.warnings {
                d.text(t(w).tone(doc::WARNING));
            }
            // GitHub's Dependabot, on the push: easy to miss in the log.
            if let Some((said, url)) = &out.security {
                d.row(|r| {
                    r.icon(ui::icon::TRIANGLE_ALERT, doc::WARNING);
                    r.text(t(said.as_str()).tone(doc::WARNING));
                    if !url.is_empty() {
                        r.fill();
                        alerts = r.link("See the alerts");
                    }
                });
            }
            // GitHub and the next zip are in the bottom bar; only the folder
            // is here.
            d.row(|r| open = r.button_icon(ui::icon::FOLDER_OPEN, "Open folder"));
        });
        if alerts {
            if let Some((_, url)) = &out.security {
                let _ = proc::xdg_open(url);
            }
        }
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

/// The jobs a check left to GitHub because they run in a container there,
/// from the result's "Skipped on this computer" list.
pub(in crate::app) fn container_only_jobs(tail: &str) -> Vec<String> {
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
