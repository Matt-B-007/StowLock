// SPDX-License-Identifier: GPL-3.0-or-later
//! The App's jobs code (part of the StowLock window).
use super::*;

impl App {
    // ------------------------------------------------------------ plumbing

    pub(super) fn pctx(&self) -> pipeline::Ctx {
        pipeline::Ctx {
            paths: self.paths.clone(),
            config: self.config.clone(),
            gh: self.gh.clone(),
            log: self.log.clone(),
            cancel: self.cancel.clone(),
            trash_dir: None,
        }
    }

    pub(super) fn send(tx: &Sender<Msg>, waker: &Waker, m: Msg) {
        let _ = tx.send(m);
        waker.wake();
    }

    /// Run a job for the project on screen, on a worker thread. One job per
    /// project at a time; its messages come back marked as that project's.
    pub(super) fn spawn_job(
        &mut self,
        label: &str,
        f: impl FnOnce(pipeline::Ctx) -> Msg + Send + 'static,
    ) {
        if self.busy.is_some() {
            self.toast("Please wait for the current step to finish.");
            return;
        }
        // A fresh stop switch: the old one may still be set from a Cancel.
        self.cancel = Arc::new(AtomicBool::new(false));
        self.busy = Some(label.to_string());
        self.session.busy_since = Some(Instant::now());
        self.session.heavy = label.starts_with("Staging")
            || label.starts_with("Checking")
            || label.starts_with("Re-checking");
        self.error = None;
        let mut pctx = self.pctx();
        let slug = self.session.slug.clone();
        pctx.log = self.log.for_project(&slug);
        let slot = self.slot_id;
        let tx = self.tx.clone();
        let ctx = self.waker.clone();
        std::thread::spawn(move || {
            proc::set_live_key(&slug);
            let m = f(pctx);
            Self::send(&tx, &ctx, Msg::For(slot, Box::new(m)));
            Self::send(&tx, &ctx, Msg::For(slot, Box::new(Msg::Done)));
        });
    }

    /// Background work for the project on screen: its answer comes back to
    /// that project even if you've switched to another one meanwhile.
    pub(super) fn spawn_for(&self, f: impl FnOnce() -> Msg + Send + 'static) {
        let slot = self.slot_id;
        self.spawn_bg(move || Msg::For(slot, Box::new(f())));
    }

    /// Background work that doesn't block the pipeline (checks, scans).
    pub(super) fn spawn_bg(&self, f: impl FnOnce() -> Msg + Send + 'static) {
        let tx = self.tx.clone();
        let ctx = self.waker.clone();
        std::thread::spawn(move || {
            let m = f();
            // Whatever the work was, it's over: not "running" any more.
            crate::proc::end_live_work();
            Self::send(&tx, &ctx, m)
        });
    }

    pub(super) fn toast(&mut self, s: &str) {
        self.toast = Some((s.to_string(), Instant::now()));
    }

    pub(super) fn fail(&mut self, raw: &str, step: &str) {
        let f = errors::explain(raw, step);
        self.log.error(step, raw);
        self.error = Some((f, raw.to_string()));
    }

    pub(super) fn save_config(&mut self) {
        if self.config != self.saved_config {
            match self.config.save(&self.paths) {
                Ok(_) => {
                    self.saved_config = self.config.clone();
                    HealthState::record(&self.paths, "Settings & state", true, "");
                }
                Err(e) => {
                    HealthState::record(&self.paths, "Settings & state", false, &e);
                    self.fail(&e, "settings");
                }
            }
        }
    }

    pub(super) fn refresh_env(&mut self) {
        let gh = self.gh.clone();
        self.spawn_bg(move || {
            let mut e = EnvStatus {
                checked: true,
                git: proc::which("git").is_some(),
                gh: proc::which("gh").is_some(),
                ..Default::default()
            };
            let (n, m) = git::global_identity();
            e.name = n;
            e.email = m;
            if e.gh {
                e.accounts = gh.accounts();
                if let Ok(login) = gh.login() {
                    e.orgs = gh.orgs();
                    match gh.list_repos(&login) {
                        Ok(r) => {
                            e.repos = r.iter().map(|x| (x.name.clone(), x.private)).collect();
                            e.repo_names = Some(r.into_iter().map(|r| r.name).collect());
                        }
                        Err(_) => e.offline = true,
                    }
                    e.login = Some(login);
                } else if !e.accounts.is_empty() {
                    e.offline = true;
                }
            }
            Msg::Env(Box::new(e))
        });
    }

    pub(super) fn refresh_projects(&self) {
        let paths = self.paths.clone();
        let config = self.config.clone();
        self.spawn_bg(move || Msg::Projects(pipeline::scan_projects(&paths, &config)));
    }

    pub(super) fn record_health(&mut self, update_mode: bool) {
        for s in self.log.for_project(&self.session.slug).steps() {
            for area in health::areas_for_step(&s.name, update_mode) {
                match s.status {
                    crate::logbook::StepStatus::Passed => {
                        HealthState::record(&self.paths, area, true, "")
                    }
                    crate::logbook::StepStatus::Failed => {
                        let why = s.detail.lines().next().unwrap_or("");
                        let broken = health::counts_against_stowlock(&s.name, why);
                        HealthState::record(
                            &self.paths,
                            area,
                            !broken,
                            if broken { why } else { "" },
                        )
                    }
                    _ => {}
                }
            }
        }
        self.health = HealthState::load(&self.paths);
    }

    // ------------------------------------------------------------ actions

    /// The file chooser; it takes several zips at once.
    pub(super) fn pick_zip(&mut self) {
        let start = dirs::download_dir().unwrap_or_else(util::home_dir);
        self.spawn_bg(move || Msg::Picked(pick_file_dialog(&start)));
    }

    /// Load a zip: into an empty Stage, or as a new row in the list (work on
    /// other projects carries on).
    pub(super) fn load_zip(&mut self, zip: PathBuf) {
        self.offers.retain(|o| *o != zip);
        if !zip
            .extension()
            .map(|x| x.eq_ignore_ascii_case("zip"))
            .unwrap_or(false)
        {
            self.toast("That isn't a .zip file.");
            return;
        }
        // A missing, damaged or empty zip is said now, not after staging.
        if let Some(problem) = crate::zipinfo::problem(&zip) {
            self.log.error("intake", &problem);
            // Said on an empty Stage of its own, without disturbing others.
            if has_project_or_busy(self) {
                let s = Session::new(&self.config);
                self.add_slot(s);
            }
            self.error = Some((
                crate::errors::Friendly {
                    message: problem,
                    action: None,
                },
                format!("File: {}", util::tilde(&zip)),
            ));
            self.tab = Tab::Stage;
            return;
        }
        let name = zip
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut s = Session::new(&self.config);
        s.slug = detect::slug_from_filename(&name);
        s.owner = self.env.login.clone().unwrap_or_default();
        // A longer zip name ("gimbot-v0.4.2-house-standard") still belongs to
        // the existing project it starts with.
        {
            let mut known: Vec<String> = self.projects.iter().map(|p| p.slug.clone()).collect();
            if let Some(r) = self.github_repos(&s.owner) {
                known.extend(r.iter().cloned());
            }
            if let Some(m) = detect::existing_match(&s.slug, known.iter().map(String::as_str)) {
                s.slug = m;
            }
        }
        s.zip = Some(zip.clone());
        s.zip_info = crate::zipinfo::read(&zip);
        s.same_zip = s
            .zip_info
            .as_ref()
            .is_some_and(|i| crate::zipinfo::same_as_last(&self.paths, &s.slug, &i.sha));
        s.newer_copy = crate::zipinfo::newer_copy(&zip);
        s.found_version = detect::detect_version(&zip, &self.config.tag_prefix);
        // Fill in the version (and Stable/Beta) from the zip's own files.
        if let Some(fv) = &s.found_version {
            if let Some(v) = version::parse_tag(&fv.tag, &self.config.tag_prefix) {
                s.tag = fv.tag.clone();
                s.channel = if v.pre.is_empty() {
                    Channel::Stable
                } else {
                    Channel::Beta
                };
            }
        }
        if self.config.auto_check {
            s.auto_stage = Some(Instant::now());
        }
        self.place_session(s);
        if self.replace_ask.is_some() {
            // The "already in the list" question decides where it goes.
            return;
        }
        self.zip_placed();
    }

    /// The new zip has its place in the list (at once, or after the "already
    /// in the list" question): a run of its own in the log, on Stage.
    pub(super) fn zip_placed(&mut self) {
        self.error = None;
        self.log
            .for_project(&self.session.slug)
            .begin_run(&format!("Stage {}", self.session.slug));
        if let Some(zip) = &self.session.zip {
            let about = self
                .session
                .zip_info
                .as_ref()
                .map(|i| format!(" ({})", i.describe()))
                .unwrap_or_default();
            self.log
                .info("intake", &format!("Loaded {}{about}", util::tilde(zip)));
        }
        if self.session.same_zip {
            self.toast("This is the same zip as last time.");
        }
        self.tab = Tab::Stage;
        self.recompute_mode();
    }

    /// Load an existing workspace project and check it (to push edits made
    /// by hand).
    pub(super) fn load_project(&mut self, p: &ProjectInfo) {
        if self.open_project(p) {
            self.recheck();
        }
    }

    /// An existing project's page, from its folder: its releases, and
    /// checking and pushing what's there now. Nothing runs yet.
    pub(super) fn open_project(&mut self, p: &ProjectInfo) -> bool {
        let mut s = Session::new(&self.config);
        s.slug = p.slug.clone();
        s.owner = self
            .project_owner_repo(p)
            .map(|o| o.0)
            .or(ProjectsState::load(&self.paths).get(&p.slug).owner)
            .or(self.env.login.clone())
            .unwrap_or_default();
        s.archive_after = false;
        let st = StageResult {
            dir: p.dir.clone(),
            stack: Some(p.stack),
            run_command: ProjectsState::load(&self.paths)
                .get(&p.slug)
                .run_command
                .unwrap_or_else(|| detect::default_run_command(&p.dir, p.stack)),
            ..Default::default()
        };
        s.run_cmd = st.run_command.clone();
        s.pass_env = ProjectsState::load(&self.paths).get(&p.slug).pass_env;
        s.stage = Some(Arc::new(st));
        s.looking = true;
        // The folder is the project itself: it takes over its row in the list
        // (no "replace?" question), unless that row is busy.
        let same = self
            .slot_views()
            .into_iter()
            .find(|v| v.slug.eq_ignore_ascii_case(&s.slug));
        match same {
            Some(v)
                if matches!(
                    v.state,
                    slots::SlotState::Working { .. } | slots::SlotState::Waiting
                ) =>
            {
                self.toast(&format!("{} is busy; try again when it's done.", v.slug));
                return false;
            }
            Some(v) => {
                self.select_slot(v.id);
                self.session = s;
                self.error = None;
                self.build = None;
            }
            None => self.place_session(s),
        }
        self.recompute_mode();
        if self.session.mode == Mode::Update {
            if let Some(st) = self.session.stage.as_mut().map(Arc::make_mut) {
                st.changes = Some(git::changes(&p.dir));
            }
        }
        self.log
            .begin_run(&format!("Re-check {}", self.session.slug));
        self.tab = Tab::Stage;
        self.scroll_top = true;
        true
    }

    pub(super) fn recompute_mode(&mut self) {
        let ws = self.config.workspace();
        let names = self.github_repos(&self.session.owner).cloned();
        let s = &mut self.session;
        // An existing GitHub repo keeps its exact name (capitals included).
        if let Some(names) = &names {
            if let Some(exact) = names.iter().find(|n| n.eq_ignore_ascii_case(&s.slug)) {
                s.slug = exact.clone();
            }
        }
        let r = pipeline::route(&ws, &s.slug, &s.owner, names.as_deref());
        let mode = r.mode;
        s.mode = mode;
        s.local_exists = r.local;
        s.local_is_ours = r.local && ProjectsState::load(&self.paths).staged_not_pushed(&s.slug);
        s.on_github = r.on_github;
        s.deleted_on_github = r.deleted_on_github;
        if !s.commit_edited {
            s.commit_msg = version::default_commit_message(mode == Mode::New, &s.tag);
        }
    }

    /// This account's repos on GitHub, if they've been loaded.
    pub(super) fn github_repos(&self, owner: &str) -> Option<&Vec<String>> {
        self.repo_lists.get(&owner.to_ascii_lowercase())
    }

    /// Reload an account's repo list from GitHub (at most every few seconds).
    pub(super) fn refresh_repos(&mut self, owner: &str, force: bool) {
        let key = owner.to_ascii_lowercase();
        if key.is_empty() || !self.env.gh || self.repos_loading.contains(&key) {
            return;
        }
        if !force
            && self
                .repos_asked
                .get(&key)
                .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
        {
            return;
        }
        self.repos_loading.insert(key.clone());
        self.repos_asked.insert(key, Instant::now());
        let owner = owner.to_string();
        let gh = self.gh.clone();
        self.spawn_bg(move || {
            let r = gh
                .list_repos(&owner)
                .map(|v| v.into_iter().map(|r| r.name).collect());
            Msg::Repos(owner, r)
        });
    }

    /// The GitHub owner and repo a project pushes to.
    pub(super) fn project_owner_repo(&self, p: &ProjectInfo) -> Option<(String, String)> {
        let url = p.remote.as_deref()?;
        git::owner_repo(url).or_else(|| {
            let owner = ProjectsState::load(&self.paths)
                .get(&p.slug)
                .owner
                .or(self.env.login.clone())?;
            git::origin_matches(url, &owner, &p.slug).then(|| (owner, p.slug.clone()))
        })
    }

    /// The project's repo is gone from GitHub (only when that account's list is known).
    pub(super) fn gone_from_github(&self, p: &ProjectInfo) -> bool {
        let Some((owner, repo)) = self.project_owner_repo(p) else {
            return false;
        };
        self.github_repos(&owner)
            .is_some_and(|names| !names.iter().any(|n| n.eq_ignore_ascii_case(&repo)))
    }

    /// Reload the lists for every account the projects push to.
    pub(super) fn refresh_project_owners(&mut self, force: bool) {
        let mut owners: Vec<String> = self
            .projects
            .iter()
            .filter_map(|p| self.project_owner_repo(p).map(|o| o.0))
            .collect();
        if let Some(l) = self.env.login.clone() {
            owners.push(l);
        }
        owners.sort_by_key(|o| o.to_ascii_lowercase());
        owners.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        for o in owners {
            self.refresh_repos(&o, force);
        }
    }

    pub(super) fn existing_tags(&self) -> Vec<String> {
        self.tags_for(&self.session.slug)
    }

    /// A project's tags. Screens ask on every frame, so the answer is kept
    /// for a few seconds (asking git starts a process each time), and
    /// forgotten when a job ends (a push or a clone changes them).
    pub(super) fn tags_for(&self, slug: &str) -> Vec<String> {
        let dir = self.config.workspace().join(slug);
        if let Some((at, t)) = self.tags_cache.borrow().get(&dir) {
            if at.elapsed() < Duration::from_secs(5) {
                return t.clone();
            }
        }
        let t = if git::is_repo(&dir) {
            git::tags(&dir)
        } else {
            Vec::new()
        };
        self.tags_cache
            .borrow_mut()
            .insert(dir, (Instant::now(), t.clone()));
        t
    }

    /// Stage & check: now, or in line if other projects are being checked.
    /// Why Stage & check can't be pressed now (said beside the button).
    pub(super) fn stage_blocker(&self) -> Option<String> {
        let s = &self.session;
        let folder_ok =
            s.mode == Mode::Update || !s.local_exists || s.local_is_ours || s.replace_local;
        if let Some(p) = detect::name_problem(&s.slug) {
            Some(p)
        } else if !folder_ok && s.deleted_on_github {
            Some("This repo was deleted on GitHub: tick \"Create it again\" above, or type another name.".to_string())
        } else if !folder_ok {
            Some("A folder with this name already exists: tick \"Replace the existing folder\" above, or type another name.".to_string())
        } else {
            None
        }
    }

    /// Zips just added start their checks by themselves (Settings › Checks),
    /// once GitHub's list of repos is in (it decides new repo or update).
    /// Anything that needs a decision first (a name problem, a folder in the
    /// way) leaves it to the Stage & check button.
    pub(super) fn start_added_zips(&mut self) {
        if self.replace_ask.is_some() {
            return;
        }
        let ids: Vec<u64> = self
            .slot_views()
            .iter()
            .map(|v| v.id)
            .chain(std::iter::once(self.slot_id))
            .collect();
        for id in ids {
            self.with_slot(id, |a| {
                let Some(at) = a.session.auto_stage else {
                    return;
                };
                let s = &a.session;
                if s.zip.is_none()
                    || s.stage.is_some()
                    || s.archive_only
                    || s.queued.is_some()
                    || a.busy.is_some()
                    || a.error.is_some()
                    || !a.config.auto_check
                    || a.stage_blocker().is_some()
                {
                    a.session.auto_stage = None;
                    return;
                }
                let owner = s.owner.to_ascii_lowercase();
                // A moment to see what was added; and the repo list.
                let wait = Duration::from_millis(700);
                if at.elapsed() < wait || a.repos_loading.contains(&owner) {
                    a.repaint_after(Duration::from_millis(150));
                    return;
                }
                a.session.auto_stage = None;
                a.stage();
            });
        }
    }

    pub(super) fn stage(&mut self) {
        if self.session.zip.is_none() || self.busy.is_some() {
            return;
        }
        if self.room_for_checks() {
            self.stage_now();
        } else {
            self.session.review_when_ready = true;
            self.queue_current(slots::Queued::Stage);
        }
    }

    pub(super) fn stage_now(&mut self) {
        let Some(zip) = self.session.zip.clone() else {
            return;
        };
        self.session.review_when_ready = true;
        if let Some(i) = &self.session.zip_info {
            crate::zipinfo::remember(&self.paths, &self.session.slug, &i.sha);
        }
        let s = &self.session;
        let req = StageRequest {
            zip,
            slug: s.slug.clone(),
            owner: s.owner.clone(),
            mode: s.mode,
            replace_local: s.replace_local,
            description: s.description.clone(),
            license: s.license.clone(),
            license_holder: self.config.license_holder.clone(),
        };
        self.session.stage = None;
        self.session.checks = None;
        self.session.outcome = None;
        self.session.confirm = false;
        self.session.jobs = None;
        self.session.job_memo.clear();
        self.session.rechecking.clear();
        self.log
            .for_project(&self.session.slug)
            .begin_run(&format!("Stage {}", self.session.slug));
        let tx = self.tx.clone();
        let ectx = self.waker.clone();
        let slot = self.slot_id;
        self.spawn_job("Staging", move |pctx| {
            let r = pipeline::stage(&pctx, &req);
            if let Ok(st) = &r {
                Self::send(
                    &tx,
                    &ectx,
                    Msg::For(slot, Box::new(Msg::Staged(Ok(st.clone())))),
                );
                let checks = pipeline::run_checks(&pctx, &req.slug, &st.dir, st.stack());
                return Msg::Checked(checks);
            }
            Msg::Staged(r)
        });
    }

    pub(super) fn recheck(&mut self) {
        self.recheck_jobs(Vec::new());
    }

    /// Check once more with the sandbox off (Settings stays as it is).
    pub(super) fn recheck_without_sandbox(&mut self) {
        self.session.no_sandbox_once = true;
        self.log.info("tests", "Checking once without the sandbox");
        self.recheck_jobs(Vec::new());
    }

    /// Check again: everything, or only the given workflow jobs (a quick
    /// re-check of what failed; the full check still runs before a push).
    pub(super) fn recheck_jobs(&mut self, jobs: Vec<String>) {
        if self.session.stage.is_none() || self.busy.is_some() {
            return;
        }
        if self.room_for_checks() {
            self.recheck_jobs_now(jobs);
        } else {
            self.session.review_when_ready = jobs.is_empty();
            let no_sandbox = std::mem::take(&mut self.session.no_sandbox_once);
            self.queue_current(slots::Queued::Recheck { jobs, no_sandbox });
        }
    }

    pub(super) fn recheck_jobs_now(&mut self, jobs: Vec<String>) {
        self.session.review_when_ready = jobs.is_empty();
        let Some(st) = self.session.stage.clone() else {
            return;
        };
        let slug = self.session.slug.clone();
        self.session.checks = None;
        self.session.looking = false;
        // The workflow may have changed (a fixed zip, or an edit by hand).
        self.session.jobs = None;
        self.session.rechecking = jobs.clone();
        if jobs.is_empty() {
            self.session.job_memo.clear();
        }
        let label = if jobs.is_empty() {
            "Checking".to_string()
        } else {
            format!("Re-checking {}", jobs.join(", "))
        };
        let no_sandbox = std::mem::take(&mut self.session.no_sandbox_once);
        self.spawn_job(&label, move |mut pctx| {
            if no_sandbox {
                pctx.config.sandbox_checks = false;
            }
            let _ = crate::cleanup::cleanup(&st.dir, st.stack());
            Msg::Checked(pipeline::run_checks_of(
                &pctx,
                &slug,
                &st.dir,
                st.stack(),
                &jobs,
            ))
        });
        if let Some(st) = self.session.stage.as_mut().map(Arc::make_mut) {
            let files = git::files_to_commit(&st.dir);
            let (w, b) = crate::cleanup::size_check(&st.dir, &files);
            st.warn_files = w;
            st.block_files = b;
            st.files = files.len();
            if self.session.mode == Mode::Update {
                st.changes = Some(git::changes(&st.dir));
            }
        }
    }

    pub(super) fn push(&mut self) {
        let s = &self.session;
        let req = PushRequest {
            slug: s.slug.clone(),
            owner: s.owner.clone(),
            mode: s.mode,
            private: s.private,
            description: s.description.clone(),
            topics: s
                .topics
                .split(',')
                .map(|t| detect::kebab(t.trim()))
                .filter(|t| !t.is_empty())
                .collect(),
            tag: s.tag.trim().to_string(),
            channel: s.channel,
            commit_message: if s.commit_msg.trim().is_empty() {
                version::default_commit_message(s.mode == Mode::New, &s.tag)
            } else {
                s.commit_msg.clone()
            },
            archive_zip: if s.archive_after { s.zip.clone() } else { None },
            archive_move: s.archive_move,
        };
        self.session.confirm = false;
        let label = format!(
            "Push {}/{}{}",
            req.owner,
            req.slug,
            if req.tag.is_empty() {
                String::new()
            } else {
                format!(" {}", req.tag)
            }
        );
        self.log.for_project(&req.slug).set_run_label(&label);
        self.spawn_job("Pushing", move |pctx| {
            Msg::Pushed(pipeline::push(&pctx, &req))
        });
    }

    pub(super) fn archive_only(&mut self) {
        let Some(zip) = self.session.zip.clone() else {
            return;
        };
        let slug = self.session.slug.clone();
        let tag = self.session.tag.trim().to_string();
        let mv = self.session.archive_move;
        self.log
            .for_project(&slug)
            .begin_run(&format!("Archive Only {slug}"));
        self.spawn_job("Archiving", move |pctx| {
            Msg::Archived(pipeline::archive_only(
                &pctx,
                &zip,
                &slug,
                if tag.is_empty() { None } else { Some(&tag) },
                mv,
            ))
        });
    }

    pub(super) fn run_selftest(&mut self) {
        if self.selftest_running {
            return;
        }
        // Its results are on Health, wherever it was started from.
        self.tab = Tab::Health;
        self.scroll_top = true;
        // It waits for projects being checked, rather than slowing them down.
        if self.heavy_running() > 0 {
            self.selftest_waiting = true;
            self.toast("The self-test starts when the checks running now finish.");
            return;
        }
        self.selftest_running = true;
        let paths = self.paths.clone();
        let online = false; // the sign-in check runs whenever you're signed in
        self.spawn_bg(move || {
            let r = selftest::run(&paths, online);
            r.apply_to_health(&paths);
            let saved = report::save_report(&paths, "selftest", &r.to_markdown()).ok();
            Msg::SelfTest(Box::new(r), saved)
        });
    }

    pub(super) fn check_updates(&mut self, manual: bool) {
        self.update_manual = manual;
        if manual {
            self.update_note = Some("Checking for updates…".into());
        }

        let paths = self.paths.clone();
        let repo = self.config.update_repo.clone();
        let beta = self.config.beta_updates();
        let tx = self.tx.clone();
        let ctx = self.waker.clone();
        std::thread::spawn(move || {
            let r = updater::check(&paths, &repo, beta);
            let _ = manual;
            Self::send(&tx, &ctx, Msg::UpdateChecked(r));
        });
    }

    /// Look at which of the family's tools are installed (in the background).
    pub(super) fn survey_tools(&mut self) {
        let stacks: Vec<_> = self.projects.iter().map(|p| p.stack).collect();
        self.spawn_bg(move || Msg::FamilyTools(crate::tools::survey(&stacks)));
    }

    /// Install packages with pacman through the desktop's password prompt.
    pub(super) fn install_tools(&mut self, packages: Vec<String>, recheck: bool) {
        self.tools_busy = true;
        let log = self.log.clone();
        self.spawn_for(move || {
            Msg::FamilyToolsInstalled(crate::tools::install(&packages, &log), recheck)
        });
    }

    /// Install a Python or Node tool for checks, then check again.
    pub(super) fn install_for_checks(&mut self, hint: String) {
        self.tools_busy = true;
        let log = self.log.for_project(&self.session.slug);
        let tools = pipeline::tools_dir(&self.paths);
        self.spawn_for(move || {
            Msg::FamilyToolsInstalled(crate::tools::install_for_checks(&hint, &tools, &log), true)
        });
    }

    /// The Install button (or, without a password prompt, the command).
    pub(super) fn install_button(&mut self, d: &mut Doc, packages: &[String], recheck: bool) {
        if packages.is_empty() {
            return;
        }
        if self.tools_busy {
            d.row(|r| {
                r.spinner();
                r.text("Installing (approve the password prompt)…");
            });
            return;
        }
        let label = format!("Install {}", packages.join(", "));
        let idle = self.busy.is_none();
        let mut go = false;
        d.row(|r| {
            go = r.add(
                B::button(&label)
                    .icon(ui::icon::DOWNLOAD)
                    .enabled(idle)
                    .tip(format!(
                        "Runs {} after you approve your password prompt",
                        crate::tools::pacman_command(packages)
                    )),
            );
        });
        if go {
            self.install_tools(packages.to_vec(), recheck);
        }
    }

    /// A desktop notification, only while StowLock isn't the window in front.
    pub(super) fn notify(&self, title: &str, body: &str) {
        if self.config.desktop_notifications && !self.was_focused {
            proc::notify(title, body);
        }
    }

    /// A desktop notification with an Open button that shows this project.
    pub(super) fn notify_open(&self, title: &str, body: &str, slot: u64) {
        if !self.config.desktop_notifications || self.was_focused {
            return;
        }
        let tx = self.tx.clone();
        let ctx = self.waker.clone();
        let (title, body) = (title.to_string(), body.to_string());
        std::thread::spawn(move || {
            if proc::notify_and_wait(&title, &body, "Open") {
                Self::send(&tx, &ctx, Msg::Show(slot));
            }
        });
    }

    /// Ask rustup whether a newer stable Rust is out (in the background).
    pub(super) fn check_rust(&mut self) {
        let paths = self.paths.clone();
        self.spawn_bg(move || Msg::Rust(crate::rustcheck::check(&paths)));
    }

    /// Run `rustup update stable` (or `rustup default stable`) in the background.
    pub(super) fn update_rust(&mut self) {
        let Some(state) = self.rust.clone() else {
            return;
        };
        self.rust_busy = true;
        self.log.info("rust", "Updating Rust with rustup");
        self.spawn_bg(move || Msg::RustUpdated(crate::rustcheck::update(&state)));
    }

    /// The "newer Rust" notice on the Stage screen.
    pub(super) fn rust_notice(&mut self, d: &mut Doc) {
        use crate::rustcheck::RustState;
        if self.rust_later && !self.rust_busy {
            return;
        }
        let text = match &self.rust {
            Some(RustState::UpdateAvailable { have, newest }) => format!(
                "Rust {newest} is available (you have {have}). GitHub uses the newest, so update before checking Rust projects."
            ),
            Some(RustState::NoDefault) => {
                "rustup is installed but has no Rust version yet, so Rust projects can't be checked.".into()
            }
            _ => return,
        };
        let action = if self.rust == Some(RustState::NoDefault) {
            "Set up Rust"
        } else {
            "Update Rust"
        };
        let (busy, idle) = (self.rust_busy, self.busy.is_none());
        let (mut update, mut later) = (false, false);
        d.banner(doc::ACCENT, |d| {
            if busy {
                d.row(|r| {
                    r.spinner();
                    r.text("Updating Rust with rustup (a minute or two)…");
                });
                return;
            }
            d.text(text);
            d.row(|r| {
                update = r.primary(action, idle);
                later = r.button("Later");
            });
        });
        d.space(6.0);
        if update {
            self.update_rust();
        }
        if later {
            self.rust_later = true;
        }
    }

    pub(super) fn apply_update(&mut self, tag: String) {
        self.update = UpdateState::Working(tag.clone());
        let paths = self.paths.clone();
        let repo = self.config.update_repo.clone();
        let log = self.log.clone();
        self.spawn_bg(move || Msg::UpdateApplied(updater::apply(&paths, &repo, &tag, &log)));
    }

    /// Follow GitHub's build for a pushed commit: check every 15 seconds for
    /// up to 40 minutes. No build within 90 seconds means the project has none.
    pub(super) fn watch_build(&mut self, commit: String, tag: Option<String>) {
        let local_passed = self
            .session
            .checks
            .as_ref()
            .map(|c| c.tests.status == TestStatus::Passed)
            .unwrap_or(false);
        let (owner, slug) = (self.session.owner.clone(), self.session.slug.clone());
        self.watch_build_for(owner, slug, commit, tag, local_passed);
    }

    /// Watch GitHub's build of `commit` until it passes or fails.
    pub(super) fn watch_build_for(
        &mut self,
        owner: String,
        slug: String,
        commit: String,
        tag: Option<String>,
        local_passed: bool,
    ) {
        // Unique across every project in the list.
        self.next_watch += 1;
        let id = self.next_watch;
        let slot = self.slot_id;
        self.build = Some(BuildWatch {
            id,
            owner: owner.clone(),
            slug: slug.clone(),
            tag,
            commit: commit.clone(),
            status: None,
            local_passed,
            dismissed: false,
            progress: None,
        });
        let gh = self.gh.clone();
        let tx = self.tx.clone();
        let ctx = self.waker.clone();
        let (first, every) = self.build_poll;
        std::thread::spawn(move || {
            use crate::github::Build;
            let start = std::time::Instant::now();
            std::thread::sleep(std::time::Duration::from_secs(first));
            // How long each workflow usually takes: looked up once each.
            let mut known: std::collections::HashMap<String, u64> = Default::default();
            // GitHub stops a job after 6 hours; a little more for queueing.
            const LONGEST: u64 = 6 * 60 * 60 + 30 * 60;
            let mut failures = 0u32; // GitHub not answering, in a row
            let mut last_url = String::new();
            let mut last_err = String::new();
            loop {
                let r = gh.build_status(&owner, &slug, &commit);
                let done = match &r {
                    Ok(b) if b.finished() => true,
                    Ok(Build::None) => start.elapsed().as_secs() > 90,
                    // Running; or a hiccup at GitHub (a 502, no network for
                    // a while) isn't the end: keep asking, less often.
                    _ => false,
                };
                match &r {
                    Ok(b) => {
                        failures = 0;
                        if let Build::Running { url } = b {
                            last_url = url.clone();
                        }
                    }
                    Err(e) => {
                        failures += 1;
                        last_err = e.lines().next().unwrap_or("").to_string();
                    }
                }
                // Once more when it fails: which jobs those were.
                let failed = matches!(r, Ok(Build::Failed { .. }));
                if failed || matches!(r, Ok(Build::Running { .. })) {
                    if let Some(p) = gh
                        .build_progress(&owner, &slug, &commit, &known)
                        .ok()
                        .filter(|p| !failed || !p.jobs.is_empty())
                    {
                        known.extend(p.typicals.iter().cloned());
                        Self::send(
                            &tx,
                            &ctx,
                            Msg::For(slot, Box::new(Msg::BuildProgress(id, p))),
                        );
                    }
                }
                let quiet_none = matches!(r, Ok(Build::None)) && !done;
                // A passing hiccup isn't worth a line in the log each time.
                let quiet_err = r.is_err() && failures != 1 && !failures.is_multiple_of(10);
                if !quiet_none && !quiet_err {
                    Self::send(&tx, &ctx, Msg::For(slot, Box::new(Msg::Build(id, r))));
                }
                if done {
                    break;
                }
                if start.elapsed().as_secs() > LONGEST {
                    // Never leave the window saying "still building" when
                    // nothing is watching any more.
                    let why = if failures > 0 {
                        format!("GitHub kept failing to answer ({last_err})")
                    } else {
                        "it ran for more than six hours".to_string()
                    };
                    let lost = Build::Lost {
                        url: last_url.clone(),
                        why,
                    };
                    Self::send(
                        &tx,
                        &ctx,
                        Msg::For(slot, Box::new(Msg::Build(id, Ok(lost)))),
                    );
                    break;
                }
                // After failures, wait longer each time (up to 5 minutes).
                let wait = every
                    .saturating_mul(1 << failures.min(4))
                    .min(300)
                    .max(every);
                std::thread::sleep(std::time::Duration::from_secs(wait));
            }
        });
        self.save_watches();
    }

    /// Watch the same build again (after a re-run started here or on GitHub).
    pub(super) fn rewatch_build(&mut self) {
        if let Some(w) = &self.build {
            let (o, s, c, t, l) = (
                w.owner.clone(),
                w.slug.clone(),
                w.commit.clone(),
                w.tag.clone(),
                w.local_passed,
            );
            self.confirm_remove_tag = false;
            self.watch_build_for(o, s, c, t, l);
        }
    }

    /// Ask GitHub to re-run the failed jobs, then watch again.
    pub(super) fn rerun_build(&mut self, run_url: String) {
        let Some(w) = &self.build else { return };
        let (owner, slug) = (w.owner.clone(), w.slug.clone());
        let gh = self.gh.clone();
        self.spawn_for(move || Msg::Rerun(gh.rerun_failed(&owner, &slug, &run_url)));
    }

    pub(super) fn fix_release(
        &mut self,
        finish: bool,
        owner: String,
        slug: String,
        tag: String,
        beta: bool,
    ) {
        let ctx = self.pctx();
        self.spawn_for(move || {
            let r = if finish {
                pipeline::finish_release(&ctx, &owner, &slug, &tag, beta)
            } else {
                pipeline::remove_release(&ctx, &owner, &slug, &tag)
            };
            let fixed = FixedRelease {
                owner,
                slug,
                tag,
                finished: finish,
            };
            Msg::ReleaseFixed(fixed, r.map(|_| ()))
        });
    }
}

/// Is a project (or work) on Stage right now?
fn has_project_or_busy(a: &App) -> bool {
    slots::has_project(&a.session) || a.busy.is_some()
}
