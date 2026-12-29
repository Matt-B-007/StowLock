// SPDX-License-Identifier: GPL-3.0-or-later
//! The checks while they run: the job lanes, the ring with the time left,
//! and the folded sections.
use super::*;

impl App {
    /// One row per workflow job: waiting, running, passed, failed, or only
    /// on GitHub.
    pub(in crate::app) fn job_lanes(&mut self, d: &mut Doc, dir: &Path) {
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
                    format!("{} passed", util::count(n, "step")),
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
                // Said in words too, not only by the light's colour.
                ui::Lane::Running if detail.is_empty() => "Running".into(),
                ui::Lane::Running => format!("Running: {detail}"),
                ui::Lane::Failed if detail.is_empty() => "Failed".into(),
                ui::Lane::Failed => format!("Failed: {detail}"),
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
    pub(in crate::app) fn fold_section(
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
    pub(in crate::app) fn checks_ring(&mut self, d: &mut Doc) {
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
            r.ring(frac, &big, small, doc::INFO);
            r.text(t(head).heading());
        });
        // Its words change as the estimate does: two lines kept, so the
        // job list below stays put.
        d.text(muted(line).lines(2));
        self.repaint_after(Duration::from_secs(1));
    }

    /// The checks passed and nothing's pushed yet.
    pub(in crate::app) fn checks_passed(&self) -> bool {
        self.busy.is_none()
            && self.session.outcome.is_none()
            && self
                .session
                .checks
                .as_ref()
                .is_some_and(|c| c.tests.status == TestStatus::Passed && !c.partial)
    }

    /// The project's workflow jobs: those run here, in order, and those
    /// that run only on GitHub (read once per staged folder).
    pub(in crate::app) fn ensure_jobs(&mut self, dir: &Path) {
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
}
