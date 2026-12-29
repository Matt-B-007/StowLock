// SPDX-License-Identifier: GPL-3.0-or-later
//! The App's bug report code (part of the StowLock window).
use super::*;

impl App {
    pub(super) fn redact_ctx(&self) -> RedactContext {
        let mut rc = RedactContext::local(&self.config.workspace());
        rc.logins = self.env.accounts.iter().map(|a| a.login.clone()).collect();
        if let Some(l) = &self.env.login {
            if !rc.logins.contains(l) {
                rc.logins.push(l.clone());
            }
        }
        rc.orgs = self.env.orgs.clone();
        // Everything that could name a project: GitHub repos (with their real
        // visibility), workspace folders, archive folders, push history and the
        // loaded zip. Unknown visibility is treated as private.
        let mut repos: Vec<(String, bool)> = self.env.repos.clone();
        let mut add = |name: &str| {
            if !name.is_empty() && !repos.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
                repos.push((name.to_string(), true));
            }
        };
        for p in self.projects.iter() {
            add(&p.slug);
        }
        if let Ok(rd) = std::fs::read_dir(self.config.archive_root()) {
            for e in rd.flatten() {
                add(&e.file_name().to_string_lossy());
            }
        }
        for h in &self.history.pushes {
            add(&h.slug);
        }
        add(&self.session.slug);
        if let Some(z) = &self.session.zip {
            let name = z
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            add(&detect::slug_from_filename(&name));
        }
        for e in self.log.entries() {
            if let Some(rest) = e.message.strip_prefix("Loaded ") {
                let name = rest.rsplit('/').next().unwrap_or(rest);
                add(&detect::slug_from_filename(name));
            }
        }
        rc.repos = repos;
        rc.include_public_repo_names = self.bug.include_public;
        rc.include_username = self.bug.include_username;
        rc.extra_words = self.config.report_hide_words.clone();
        rc
    }

    /// projects.json, read again only when it has changed on disk (the
    /// Projects screen asks for it on every frame).
    pub(super) fn saved_projects(&mut self) -> Arc<ProjectsState> {
        let file = self.paths.projects_file();
        let changed = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        if let Some((when, s)) = &self.saved_cache {
            if *when == changed && changed.is_some() {
                return s.clone();
            }
        }
        let s = Arc::new(ProjectsState::load(&self.paths));
        self.saved_cache = Some((changed, s.clone()));
        s
    }

    /// Rebuild the report preview, and the counts shown beside it (worked
    /// out here rather than on every frame).
    pub(super) fn refresh_bug_preview(&mut self) {
        self.bug.preview = self.build_bug_report();
        self.bug.hidden = count_hidden(&self.bug.preview);
        self.bug.crashes = std::fs::read_dir(self.paths.reports_dir())
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.file_name().to_string_lossy().starts_with("crash-"))
                    .count()
            })
            .unwrap_or(0);
    }

    pub(super) fn open_bug_report(&mut self) {
        self.tab = Tab::Report;
        self.bug.created = chrono::Local::now();
        self.bug.saved_to = None;
        self.bug.confirm_issue = false;
        self.refresh_bug_preview();
    }

    /// Download the previewed report as a .txt file, to a folder the user picks.
    pub(super) fn download_bug_report(&mut self) {
        let text = self.bug.preview.clone();
        let name = report::bug_report_file_name(&self.bug.created);
        let start = dirs::download_dir().unwrap_or_else(util::home_dir);
        self.bug.saving = true;
        self.spawn_bg(move || {
            let r = match save_file_dialog(&start, &name) {
                None => Ok(None),
                Some(path) => util::atomic_write(&path, text.as_bytes())
                    .map(|_| Some(path.clone()))
                    .map_err(|e| format!("Couldn't save {}: {e}", util::tilde(&path))),
            };
            Msg::BugDownloaded(r)
        });
    }

    pub(super) fn excluded(&self, section: &str) -> bool {
        self.bug.excluded.iter().any(|x| x == section)
    }

    pub(super) fn refresh_attempts(&mut self) {
        self.attempts = crate::attempts::list(&self.config.workspace());
        self.clean_attempts();
    }

    /// Apply the clean-up rules: attempts for a project that has been pushed
    /// since, all but the newest few per project, and old ones go (folders to
    /// the Trash, so nothing is lost for good).
    pub(super) fn clean_attempts(&mut self) {
        let pushed: Vec<(String, String)> = self
            .history
            .pushes
            .iter()
            .map(|r| (r.slug.clone(), r.stamp()))
            .collect();
        let now = chrono::Local::now().format("%Y-%m-%d-%H%M%S").to_string();
        let gone =
            crate::attempts::to_clean(&self.attempts, &pushed, self.config.attempt_days, &now);
        if gone.is_empty() {
            return;
        }
        let ctx = self.pctx();
        let mut n = 0;
        for a in &gone {
            if crate::attempts::delete(a, |p| ctx.trash(p)).is_ok() {
                n += 1;
            }
        }
        if n > 0 {
            self.log.info(
                "attempts",
                &format!(
                    "Cleared {} (pushed since, or old)",
                    util::count(n, "saved attempt")
                ),
            );
        }
        self.attempts = crate::attempts::list(&self.config.workspace());
    }

    /// Saved attempts you haven't seen on Projects yet.
    pub(super) fn unseen_attempts(&self) -> usize {
        self.attempts
            .iter()
            .filter(|a| a.when.as_str() > self.config.attempts_seen.as_str())
            .count()
    }

    /// How checks run on this computer, for bug reports.
    pub(super) fn checks_mode(&self) -> String {
        let c = &self.config;
        let mut v = Vec::new();
        if c.clean_test_home {
            if c.sandbox_checks && crate::sandbox::available() {
                v.push("sandboxed");
            } else if c.sandbox_checks {
                v.push("not sandboxed (bubblewrap not available)");
            } else {
                v.push("not sandboxed");
            }
            v.push("clean home");
        } else {
            v.push("your own home folder");
        }
        if c.github_fonts {
            v.push("GitHub's fonts");
        }
        if c.offline_checks {
            v.push("offline");
        }
        if c.exact_github_checks {
            v.push("exact mode");
        }
        v.join(" · ")
    }

    pub(super) fn build_bug_report(&self) -> String {
        let s = &self.session;
        // With other projects in the list, only this one's lines and runs
        // (unless you add the others).
        let others_in = !self.excluded("Other active projects");
        let only = (!others_in && !s.slug.is_empty()).then_some(s.slug.as_str());
        let others: Vec<String> = if others_in {
            self.slot_views()
                .into_iter()
                .filter(|v| !v.current)
                .map(|v| format!("{}: {}", v.slug, v.state.words()))
                .collect()
        } else {
            Vec::new()
        };
        let input = ReportInput {
            title: "bug report".into(),
            what_doing: self.bug.what.clone(),
            expected: self.bug.expected.clone(),
            env: report::EnvInfo {
                checks: self.checks_mode(),
                ..report::collect_env(Some(self.env.login.is_some()), self.env.secure())
            },
            session: if s.slug.is_empty()
                || self.bug.excluded.iter().any(|x| x == "Current project")
            {
                None
            } else {
                Some(SessionInfo {
                    owner: s.owner.clone(),
                    slug: s.slug.clone(),
                    mode: s.effective_mode().badge().into(),
                    channel: crate::version::badge(&s.tag, s.channel).into(),
                    tag: s.tag.clone(),
                    stack: s
                        .stage
                        .as_ref()
                        .map(|x| x.stack().name().to_string())
                        .unwrap_or_else(|| "not staged".into()),
                })
            },
            steps: Vec::new(),
            runs: if self.excluded("Recent runs") {
                vec![]
            } else {
                self.log.runs_for(only)
            },
            failing_command: self.log.failing_command_for(only),
            health: if self.excluded("Health") {
                vec![]
            } else {
                self.health.lines()
            },
            selftest_summary: self
                .last_selftest
                .as_ref()
                .map(|(r, _)| r.summary_with_skips()),
            problem_lines: if self.excluded("Warnings and errors") {
                vec![]
            } else {
                self.log.report_lines_for(only, 40, 100).0
            },
            log_lines: if self.excluded("Latest log lines") {
                vec![]
            } else {
                self.log.report_lines_for(only, 40, 100).1
            },
            panic: None,
            others,
            build: if self.excluded("GitHub build") {
                vec![]
            } else {
                self.build
                    .as_ref()
                    .map(BuildWatch::report_lines)
                    .unwrap_or_default()
            },
        };
        let text = report::build_report(&input, &self.redact_ctx());
        let created = format!(
            "- **Created:** {}\n",
            self.bug.created.format("%Y-%m-%d %H:%M:%S")
        );
        match text.find("\n\n") {
            Some(i) => format!("{}{}{}", &text[..i + 2], created, &text[i + 2..]),
            None => text,
        }
    }
}

impl BuildWatch {
    /// "Failed: owner/repo v1 at Tests (Arch) (cargo test)", then the key
    /// lines of the failed step's log.
    pub(super) fn report_lines(&self) -> Vec<String> {
        use crate::github::Build;
        let what = match &self.tag {
            Some(t) => format!("{}/{} {t}", self.owner, self.slug),
            None => format!("{}/{}", self.owner, self.slug),
        };
        let checks = if self.local_passed {
            " The checks here had passed."
        } else {
            ""
        };
        match &self.status {
            None | Some(Build::Running { .. }) => vec![format!("Still building: {what}")],
            Some(Build::None) => vec![format!("No GitHub build for {what}")],
            Some(Build::Passed { .. }) => vec![format!("Passed: {what}")],
            Some(Build::Cancelled { .. }) => vec![format!("Cancelled on GitHub: {what}")],
            Some(Build::Lost { why, .. }) => {
                vec![format!(
                    "No longer followed: {what} (StowLock stopped asking because {why})"
                )]
            }
            Some(Build::Failed { step, log, .. }) => {
                let mut v = vec![format!("**Failed:** {what} at {step}.{checks}")];
                v.extend(crate::logbook::key_lines(log, 20));
                v
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_build_says_where_in_the_report() {
        let mut w = BuildWatch {
            id: 1,
            owner: "me".into(),
            slug: "app".into(),
            tag: Some("v1.2.0".into()),
            commit: String::new(),
            status: None,
            local_passed: true,
            dismissed: false,
            progress: None,
        };
        assert_eq!(w.report_lines(), vec!["Still building: me/app v1.2.0"]);
        w.status = Some(crate::github::Build::Failed {
            url: String::new(),
            step: "arch (cargo test)".into(),
            log: "arch\tcargo test\t2026-11-27T12:00:01.1234567Z error[E0425]: cannot find value `x`\narch\tcargo test\t2026-11-27T12:00:02.1234567Z ##[error]Process completed with exit code 101.".into(),
        });
        let lines = w.report_lines();
        assert_eq!(
            lines[0],
            "**Failed:** me/app v1.2.0 at arch (cargo test). The checks here had passed."
        );
        assert!(
            lines.iter().any(|l| l.starts_with("error[E0425]")),
            "{lines:?}"
        );
        assert!(!lines.iter().any(|l| l.contains("##[")), "{lines:?}");
    }
}
