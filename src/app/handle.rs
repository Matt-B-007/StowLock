// SPDX-License-Identifier: GPL-3.0-or-later
//! What the App does when background work reports back. `handle` sends each
//! message to the function for it (the shortest are dealt with on the spot).
use super::*;

impl App {
    // ------------------------------------------------------------ messages

    pub(super) fn handle(&mut self, m: Msg) {
        if matches!(m, Msg::UpdateApplied(_)) {
            crate::updater::clear_progress();
        }
        match m {
            Msg::Env(e) => self.on_env(*e),
            Msg::Repos(owner, r) => self.on_repos(owner, r),
            Msg::Picked(list) => {
                for p in list {
                    self.load_zip(p);
                }
            }
            Msg::Pending(list) => {
                for p in list {
                    self.load_zip(p);
                }
                self.cmds.push(WindowCmd::Focus);
            }
            Msg::Offers(found) => self.take_offers(found),
            Msg::Staged(r) => self.on_staged(r),
            Msg::Rerun(r) => self.on_rerun(r),
            Msg::BuildProgress(id, p) => {
                if let Some(w) = self.build.as_mut().filter(|w| w.id == id) {
                    w.progress = Some(p);
                }
            }
            Msg::Build(id, r) => self.on_build(id, r),
            Msg::ReleaseFixed(f, r) => self.on_release_fixed(f, r),
            Msg::Checked(c) => self.on_checked(c),
            Msg::Pushed(r) => self.on_pushed(r),
            Msg::Archived(r) => self.on_archived(r),
            Msg::Projects(p) => {
                self.projects = Arc::new(p);
                self.refresh_attempts();
            }
            Msg::SelfTest(r, path) => {
                self.selftest_running = false;
                self.health = HealthState::load(&self.paths);
                self.toast(&format!("Self-test: {}", r.summary_line()));
                self.last_selftest = Some((*r, path));
            }
            Msg::FamilyTools(t) => self.tools = Some(t),
            Msg::FamilyToolsInstalled(r, recheck) => self.on_family_tools_installed(r, recheck),
            Msg::CacheSize(n) => self.cache_size = Some(n),
            Msg::CachesCleared(r) => match r {
                Ok(n) => {
                    self.cache_size = Some(0);
                    self.toast(&format!(
                        "Cleared the check caches ({})",
                        util::human_size(n)
                    ));
                }
                Err(e) => self.fail(&e, "cache"),
            },
            Msg::Rust(state) => {
                self.log.info("rust", &state.line());
                self.rust = Some(state);
            }
            Msg::RustUpdated(r) => self.on_rust_updated(r),
            Msg::UpdateChecked(r) => self.on_update_checked(r),
            Msg::UpdateApplied(r) => self.on_update_applied(r),
            Msg::RolledBack(r) => match r {
                Ok((p, v)) => {
                    self.rollback_offer = None;
                    self.update = UpdateState::Ready(format!("v{v}"), p);
                }
                Err(e) => self.toast(&format!("Couldn't go back: {e}")),
            },
            Msg::SignIn(ev) => self.on_sign_in(ev),
            Msg::Tools(o) => self.on_tools(o),
            Msg::BugDownloaded(r) => self.on_bug_saved(r),
            Msg::Done => {
                // A push or a clone may have changed the repo's tags.
                self.tags_cache.borrow_mut().clear();
                self.busy = None;
                self.session.heavy = false;
                self.session.busy_since = None;
            }
            Msg::For(id, m) => {
                let build = matches!(*m, Msg::Build(..));
                // A project taken off the list: its late messages are dropped.
                self.with_slot(id, |a| a.handle(*m));
                self.pump_queue();
                if build {
                    self.save_watches();
                }
            }
            Msg::Show(id) => {
                self.select_slot(id);
                self.cmds.push(WindowCmd::Focus);
            }
        }
    }

    // -------------------------- Setup: sign-in, accounts and tools

    /// The sign-in, tools and account were looked at.
    fn on_env(&mut self, e: EnvStatus) {
        let first = !self.env.checked;
        let rebuild_report = self.tab == Tab::Report;
        self.env = e;
        if let (Some(l), Some(names)) = (&self.env.login, &self.env.repo_names) {
            let key = l.to_ascii_lowercase();
            self.repo_lists.insert(key.clone(), names.clone());
            self.repos_stale.remove(&key);
            self.repos_asked.insert(key, Instant::now());
        } else if let Some(l) = &self.env.login {
            self.repos_stale.insert(l.to_ascii_lowercase());
        }
        if self.identity_name.is_empty() {
            self.identity_name = self.env.name.clone().unwrap_or_default();
        }
        if self.identity_email.is_empty() {
            self.identity_email = self.env.email.clone().unwrap_or_default();
        }
        if self.session.owner.is_empty() {
            self.session.owner = self.env.login.clone().unwrap_or_default();
        }
        if !self.session.slug.is_empty() && self.session.stage.is_none() {
            self.recompute_mode();
        }
        if self.env.ready() {
            HealthState::record(&self.paths, "Tools & sign-in", true, "");
        } else {
            HealthState::attention(
                &self.paths,
                "Tools & sign-in",
                "Finish setup in Settings → GitHub account",
            );
        }
        self.health = HealthState::load(&self.paths);
        if rebuild_report {
            // Sign-in details and account names arrived: refresh the preview.
            self.refresh_bug_preview();
        }
        if first {
            self.start_up();
        }
    }

    /// Once each start, after the first look: is there a newer StowLock or
    /// Rust, and old check caches go.
    fn start_up(&mut self) {
        if self.config.check_for_updates && updater::check_due(&self.paths) {
            self.check_updates(false);
        }
        if self.config.rust_update_check && crate::rustcheck::check_due(&self.paths) {
            self.check_rust();
        }
        // Project check caches unused for 30 days are removed.
        let paths = self.paths.clone();
        let log = self.log.clone();
        std::thread::spawn(move || {
            let (cleared, freed) = pipeline::clean_old_caches(&paths, 30);
            if !cleared.is_empty() {
                log.info(
                    "cache",
                    &format!(
                        "Removed check caches unused for 30 days ({}, {})",
                        cleared.len(),
                        util::human_size(freed)
                    ),
                );
            }
        });
    }

    /// An account's repos on GitHub arrived.
    fn on_repos(&mut self, owner: String, r: Result<Vec<String>, String>) {
        let key = owner.to_ascii_lowercase();
        self.repos_loading.remove(&key);
        match r {
            Ok(names) => {
                self.repos_stale.remove(&key);
                if self
                    .env
                    .login
                    .as_deref()
                    .is_some_and(|l| l.eq_ignore_ascii_case(&owner))
                {
                    self.env.repo_names = Some(names.clone());
                }
                self.repo_lists.insert(key, names);
                if owner.eq_ignore_ascii_case(&self.session.owner) && self.session.stage.is_none() {
                    self.recompute_mode();
                }
            }
            Err(_) => {
                self.repos_stale.insert(key);
            }
        }
    }

    /// Signing in to GitHub: the code, what gh says, and how it ended.
    fn on_sign_in(&mut self, ev: SignInEvent) {
        match ev {
            SignInEvent::Code(c) => {
                self.copy(&c);
                self.signin.code = Some(c);
                let _ = proc::xdg_open(auth::DEVICE_URL);
            }
            SignInEvent::Line(l) => {
                self.signin.lines.push(crate::secrets::redact_secrets(&l));
                if self.signin.lines.len() > 30 {
                    self.signin.lines.remove(0);
                }
            }
            SignInEvent::Done(r) => {
                self.signin.active = false;
                match &r {
                    Ok(l) => self.log.info("auth", &format!("Signed in as {l}")),
                    Err(e) => self.log.warn("auth", e),
                }
                self.signin.result = Some(r);
                self.refresh_env();
            }
        }
    }

    /// git and gh finished installing.
    fn on_tools(&mut self, o: Output) {
        self.tools_installing = false;
        self.log.command("setup", &o);
        self.tools_result = Some(if o.ok() {
            "git and gh are installed.".into()
        } else {
            format!(
                "Install didn't finish: {}",
                o.combined().lines().last().unwrap_or("")
            )
        });
        self.refresh_env();
    }

    /// The checks' tools finished installing: check again if that was the plan.
    fn on_family_tools_installed(&mut self, r: Result<String, String>, recheck: bool) {
        self.tools_busy = false;
        match r {
            Ok(m) => {
                self.log.info("tools", &m);
                self.toast(&m);
                self.survey_tools();
                if let Some(jobs) = self.after_podman.take() {
                    if crate::preflight::containers_available() && self.session.stage.is_some() {
                        self.recheck_jobs(jobs);
                    }
                } else if recheck && self.session.stage.is_some() && self.busy.is_none() {
                    self.recheck();
                }
            }
            Err(e) => {
                self.after_podman = None;
                self.fail(&e, "tools");
            }
        }
    }

    // ---------------- A project: staged, checked, pushed, archived

    /// The zip is unpacked and cleaned; its checks run next.
    fn on_staged(&mut self, r: Result<StageResult, String>) {
        match r {
            Ok(st) => {
                self.session.run_cmd = st.run_command.clone();
                self.session.pass_env = ProjectsState::load(&self.paths)
                    .get(&self.session.slug)
                    .pass_env;
                let dir = st.dir.clone();
                self.session.stage = Some(Arc::new(st));
                self.session.jobs = None;
                // For the countdown: the jobs, and how long each took
                // the last time the checks passed.
                self.ensure_jobs(&dir);
                self.session.usual = crate::state::usual_times(
                    &ProjectsState::load(&self.paths).get(&self.session.slug),
                );
                // Unpacked; the checks run next.
                if self.busy.is_some() {
                    self.busy = Some("Checking".into());
                }
                self.record_health(self.session.mode == Mode::Update);
                HealthState::record(&self.paths, "Zip intake", true, "");
                HealthState::record(&self.paths, "Clean-up", true, "");
                self.refresh_projects();
            }
            Err(e) => {
                self.record_health(self.session.mode == Mode::Update);
                self.fail(&e, "stage");
            }
        }
    }

    /// The checks finished.
    /// Remember how these checks went. (Stopped or skipped ones say nothing
    /// about the project; nor does running out of time here.)
    fn keep_try(&mut self, c: &Checks) {
        let problems = match c.tests.status {
            TestStatus::Passed => 0,
            TestStatus::Failed if !c.tests.summary.contains(crate::preflight::TIME_LIMIT) => {
                crate::cause::problems(&c.tests.summary, &c.tests.tail)
            }
            _ => return,
        };
        let jobs = crate::preflight::failed_jobs(&c.tests.tail).len();
        let tag = self.session.tag.trim().to_string();
        let t = crate::tries::Try {
            at: util::now_iso(),
            tag: (!tag.is_empty()).then_some(tag),
            build: None,
            problems,
            why: (problems > 0)
                .then(|| crate::cause::of(&c.tests.summary, &c.tests.tail, jobs))
                .flatten(),
            partial: c.partial,
        };
        let slug = self.session.slug.clone();
        self.add_try(&slug, t);
    }

    fn add_try(&mut self, slug: &str, t: crate::tries::Try) {
        if let Err(e) = self.tries.add(&self.paths, slug, t) {
            self.log
                .warn("tries", &format!("Couldn't save the tries: {e}"));
        }
    }

    fn on_checked(&mut self, c: Checks) {
        let ready = c.tests.status == TestStatus::Passed && c.secrets.is_empty() && !c.partial;
        self.keep_job_times(&c);
        self.keep_try(&c);
        self.session.checks = Some(Arc::new(c));
        self.session.checked_at = Some(Instant::now());
        self.record_health(self.session.mode == Mode::Update);
        // Ready means pushable: a passing check with a blocker (the
        // tag already exists, say) shows the blocker instead.
        let ready = ready && self.push_blockers_now().is_empty();
        if ready && self.session.review_when_ready && self.config.ready_popup {
            self.say_ready();
        } else if self.session.review_when_ready {
            self.say_not_ready();
        }
    }

    /// The checks you started finished, and it can't be pushed: a desktop
    /// notification, as for a pass (you may be in another window).
    fn say_not_ready(&mut self) {
        let Some(c) = self.session.checks.clone() else {
            return;
        };
        let why = self.push_blockers_now();
        let (title, what) = match c.tests.status {
            // You stopped them: you know.
            TestStatus::Cancelled => return,
            TestStatus::Failed => ("Checks failed", "open StowLock to see what to do next."),
            _ if why.iter().any(|b| pipeline::is_secret_blocker(b)) => (
                "Possible secret found",
                "it can't be pushed until you've looked at it.",
            ),
            _ if !why.is_empty() => (
                "Can't push yet",
                "the checks ran, but something's in the way.",
            ),
            _ => return,
        };
        let slot = self.slot_id;
        let body = format!("{}: {what}", self.session.slug);
        self.notify_open(title, &body, slot);
    }

    /// How long each job took, kept for next time's countdown when they passed
    /// (a re-check updates just its jobs).
    fn keep_job_times(&mut self, c: &Checks) {
        let shared = crate::proc::check_was_shared(&self.session.slug);
        let times = crate::proc::take_job_times(&self.session.slug);
        // Not from a run that shared the computer with another
        // project's check: it was slower than this project is.
        if c.tests.status == TestStatus::Passed && !times.is_empty() && !shared {
            let partial = c.partial;
            let mut usual = Default::default();
            let _ = ProjectsState::update(&self.paths, &self.session.slug, |p| {
                if !partial {
                    // Jobs come and go: ones not in this check are dropped.
                    let now: Vec<&String> = times.iter().map(|(j, _)| j).collect();
                    p.check_history.retain(|j, _| now.contains(&j));
                    p.check_secs.retain(|j, _| now.contains(&j));
                }
                for (job, secs) in &times {
                    let h = p.check_history.entry(job.clone()).or_default();
                    h.push((*secs).max(1));
                    let n = h.len().saturating_sub(crate::state::TIMES_KEPT);
                    h.drain(..n);
                    p.check_secs.insert(job.clone(), (*secs).max(1));
                }
                usual = crate::state::usual_times(p);
            });
            self.session.usual = usual;
        }
    }

    /// Say a project is ready: a pop-up or corner notice, and a desktop
    /// notification. Not a pop-up for the one you're looking at on Stage: its
    /// Ready card says so (docs/notices.md: one notice
    /// per thing).
    fn say_ready(&mut self) {
        self.session.review_when_ready = false;
        let watching = !self.in_background && self.tab == Tab::Stage && self.was_focused;
        if !watching && !self.ready.contains(&self.slot_id) {
            self.ready.push(self.slot_id);
        }
        let slot = self.slot_id;
        let what = match self.session.tag.trim() {
            "" => self.session.slug.clone(),
            t => format!("{} {t}", self.session.slug),
        };
        self.notify_open(
            "Ready to push",
            &format!("{what}: the checks passed."),
            slot,
        );
    }

    /// The push finished, or didn't.
    fn on_pushed(&mut self, r: Result<PushOutcome, String>) {
        // What happened is at the top of the page.
        self.scroll_top = true;
        self.record_health(self.session.mode == Mode::Update);
        let owner = self.session.owner.clone();
        self.refresh_repos(&owner, true);
        match r {
            Ok(out) => {
                if out.archived.is_some() && self.session.archive_move {
                    self.session.zip = None;
                }
                for w in &out.warnings {
                    self.log.warn("push", w);
                }
                if let Some((said, url)) = &out.security {
                    self.log.warn("push", &format!("{said} {url}"));
                }
                if !out.nothing_to_push {
                    HealthState::record(&self.paths, "History", true, "");
                }
                if let (false, Some(commit)) = (out.nothing_to_push, out.commit.clone()) {
                    self.watch_build(commit, out.tag.clone());
                }
                let repo = format!("{}/{}", self.session.owner, self.session.slug);
                let (title, body) = pushed_note(&repo, out.nothing_to_push);
                self.notify(title, &body);
                self.session.outcome = Some(out);
                self.history = History::load(&self.paths);
                self.health = HealthState::load(&self.paths);
                // Earlier attempts at this project are superseded.
                self.refresh_attempts();
                self.refresh_projects();
                self.refresh_env();
            }
            Err(e) => {
                self.notify("The push didn't finish", "Open StowLock to see why.");
                self.fail(&e, "push");
            }
        }
    }

    /// Archive only: the zip is filed.
    fn on_archived(&mut self, r: Result<PathBuf, String>) {
        match r {
            Ok(p) => {
                HealthState::record(&self.paths, "Archive", true, "");
                self.toast(&format!("Archived to {}", util::tilde(&p)));
                self.session = Session::new(&self.config);
            }
            Err(e) => {
                HealthState::record(&self.paths, "Archive", false, &e);
                self.fail(&e, "archive");
            }
        }
        self.health = HealthState::load(&self.paths);
        self.refresh_projects();
    }

    // -------------------------------- GitHub's builds and releases

    /// GitHub started (or refused) a re-run of the failed jobs.
    fn on_rerun(&mut self, r: Result<(), String>) {
        match r {
            Ok(()) => {
                self.log
                    .info("build", "Asked GitHub to re-run the failed jobs");
                self.toast("GitHub is re-running the failed jobs. StowLock is watching.");
                self.rewatch_build();
            }
            Err(e) => self.fail(&e, "build"),
        }
    }

    /// GitHub's build of a push: how it's going.
    fn on_build(&mut self, id: u64, r: Result<crate::github::Build, String>) {
        let Some(w) = self.build.as_mut().filter(|w| w.id == id) else {
            return;
        };
        match r {
            Ok(b) => {
                let passed = matches!(b, crate::github::Build::Passed { .. });
                let failed = matches!(b, crate::github::Build::Failed { .. });
                let what = match &w.tag {
                    Some(t) => format!("{}/{} {t}", w.owner, w.slug),
                    None => format!("{}/{}", w.owner, w.slug),
                };
                let log = self.log.for_project(&w.slug);
                match &b {
                    crate::github::Build::Failed {
                        step, log: tail, ..
                    } => {
                        log.warn("build", &format!("GitHub's build failed: {what} at {step}"));
                        for l in crate::logbook::key_lines(tail, 20) {
                            log.warn("build", &format!("  {l}"));
                        }
                    }
                    crate::github::Build::Cancelled { .. } => {
                        log.info("build", &format!("GitHub's build was cancelled: {what}"))
                    }
                    crate::github::Build::Lost { why, .. } => log.warn(
                        "build",
                        &format!("Stopped following GitHub's build of {what}: {why}"),
                    ),
                    crate::github::Build::Passed { .. } => {
                        log.info("build", &format!("GitHub's build passed: {what}"))
                    }
                    _ => {}
                }
                let ended = match &b {
                    crate::github::Build::Passed { url } => Some((url.clone(), None)),
                    crate::github::Build::Failed { url, log, .. } => {
                        Some((url.clone(), Some(log.clone())))
                    }
                    _ => None,
                };
                w.status = Some(b);
                let (slug, tag) = (w.slug.clone(), w.tag.clone());
                let jobs = after_push::finished_jobs(w)
                    .iter()
                    .filter(|j| j.1 == Some(false))
                    .count();
                let ours = format!("{}/{}", w.owner, w.slug)
                    .eq_ignore_ascii_case(&self.config.update_repo);
                let tagged = w.tag.is_some();
                if let Some((url, log)) = ended {
                    let t = crate::tries::Try {
                        at: util::now_iso(),
                        tag,
                        build: Some(url),
                        problems: match &log {
                            Some(l) => crate::cause::problems("", l).max(jobs),
                            None => 0,
                        },
                        why: log.and_then(|l| crate::cause::of("", &l, jobs.max(1))),
                        partial: false,
                    };
                    self.add_try(&slug, t);
                }
                let note = if failed {
                    Some((
                        "GitHub's build failed",
                        format!("{what}: open StowLock to see where, or re-run it."),
                    ))
                } else if passed {
                    Some((
                        "GitHub's build passed",
                        format!("{what} is built on GitHub."),
                    ))
                } else {
                    None
                };
                // Pushing StowLock itself: offer the new version now.
                if passed && ours && tagged && self.pacman_pkg.is_none() {
                    self.check_updates(true);
                }
                if let Some((title, body)) = note {
                    self.notify(title, &body);
                }
            }
            Err(e) => self
                .log
                .warn("build", &format!("Couldn't follow GitHub's build: {e}")),
        }
    }

    /// Finish the release, Remove the tag or Delete release is done.
    fn on_release_fixed(&mut self, f: FixedRelease, r: Result<(), String>) {
        if let Err(e) = r {
            return self.fail(&e, "release");
        }
        let tag = &f.tag;
        self.toast(&if f.finished {
            format!("Finished the release {tag}")
        } else {
            format!("Removed the release and tag {tag}. You can use {tag} again.")
        });
        // It can be any release in History: only the cards about this very
        // one change.
        let same = |owner: &str, slug: &str, t: &Option<String>| {
            owner.eq_ignore_ascii_case(&f.owner)
                && slug.eq_ignore_ascii_case(&f.slug)
                && t.as_deref() == Some(tag)
        };
        let s = &mut self.session;
        if let Some(o) = s
            .outcome
            .as_mut()
            .filter(|o| same(&s.owner, &s.slug, &o.tag))
        {
            o.release_failed = None;
            if !f.finished {
                o.tag = None;
            }
        }
        if let Some(w) = self
            .build
            .as_mut()
            .filter(|w| !f.finished && same(&w.owner, &w.slug, &w.tag))
        {
            // Nothing left to take down.
            w.tag = None;
        }
        self.deleting_release = None;
        self.confirm_remove_tag = false;
        self.history = History::load(&self.paths);
    }

    // --------------------- StowLock itself: updates, Rust, reports

    /// Looked for a newer StowLock.
    fn on_update_checked(&mut self, r: Result<updater::CheckResult, String>) {
        match r {
            Ok(c) => {
                HealthState::record(&self.paths, "Self-update", true, "");
                let when = crate::clock::hm(&chrono::Local::now());
                let newest = c.newest_tag.clone().unwrap_or_else(|| "none yet".into());
                let how = if c.via_sign_in {
                    " (through your GitHub sign-in)"
                } else {
                    ""
                };
                let newest_older = c
                    .newest_tag
                    .as_deref()
                    .is_some_and(|t| instance::is_older(t.trim_start_matches('v'), APP_VERSION));
                let mut note = match &c.newer {
                        Some(rel) => format!("{} is available. You have {APP_VERSION}. Checked {when}{how}.", rel.label()),
                        None if newest_older => format!(
                            "You have the newest version ({APP_VERSION}). {newest} on GitHub counts as older than yours, so it isn't offered. Checked {when}{how}."
                        ),
                        None => format!(
                            "You have the newest version ({APP_VERSION}). Newest on GitHub: {newest}. Checked {when}{how}."
                        ),
                    };
                if let Some(b) = &c.newer_beta {
                    note.push_str(&format!(
                        " A beta ({}) is available: switch the Update channel to Beta to try it.",
                        b.trim_start_matches('v')
                    ));
                }
                self.update_note = Some(note);
                match c.newer {
                    Some(rel) => self.update = UpdateState::Available(rel),
                    None if self.update_manual => {
                        self.toast(&format!("You have the newest version ({APP_VERSION})."))
                    }
                    None => {}
                }
            }
            Err(e) => {
                self.log
                    .warn("update", &format!("Update check failed: {e}"));
                self.update_note = Some(e.clone());
                if self.update_manual {
                    self.toast(&e);
                }
            }
        }
    }

    /// The new StowLock is in place, or why not.
    fn on_update_applied(&mut self, r: Result<PathBuf, String>) {
        match r {
            Ok(p) => {
                let tag = match &self.update {
                    UpdateState::Working(t) => t.clone(),
                    _ => String::new(),
                };
                self.update = UpdateState::Ready(tag, p);
            }
            Err(e) => {
                HealthState::record(&self.paths, "Self-update", false, &e);
                self.update = UpdateState::Failed(e);
            }
        }
    }

    /// `rustup update` finished.
    fn on_rust_updated(&mut self, r: Result<(String, String), String>) {
        self.rust_busy = false;
        match r {
            Ok((v, what)) => {
                self.log.info("rust", &what);
                self.toast(&what);
                self.rust = Some(crate::rustcheck::RustState::UpToDate { version: v });
            }
            Err(e) => self.fail(&e, "rust"),
        }
    }

    /// The bug report was saved to a file (None: cancelled).
    fn on_bug_saved(&mut self, r: Result<Option<PathBuf>, String>) {
        self.bug.saving = false;
        match r {
            Ok(Some(p)) => {
                self.log.info("report", "Bug report downloaded");
                self.bug.saved_to = Some(p);
            }
            Ok(None) => {}
            Err(e) => self.fail(&e, "report"),
        }
    }
}

/// The desktop notification after a push: (title, text). With nothing new to
/// push there's no build to watch either.
fn pushed_note(repo: &str, nothing_new: bool) -> (&'static str, String) {
    if nothing_new {
        (
            "Nothing to push",
            format!("{repo}: GitHub already has this version of the files."),
        )
    } else {
        (
            "Pushed to GitHub",
            format!("{repo}: StowLock is watching GitHub's build."),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::pushed_note;

    #[test]
    fn a_push_with_nothing_new_says_so() {
        let (title, body) = pushed_note("me/app", true);
        assert_eq!(title, "Nothing to push");
        assert!(!body.contains("watching"), "{body}");
        assert_eq!(pushed_note("me/app", false).0, "Pushed to GitHub");
    }
}
