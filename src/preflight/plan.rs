// SPDX-License-Identifier: GPL-3.0-or-later
//! Running a project's GitHub workflow here, step by step, as GitHub would.
//!
//! `run_plan` goes through the steps. For each: `start_job` (a fresh home for
//! each job), `prepare` (its command, folder, variables and time limit), run
//! it, then `passed`, `cant_run_here` or `failed`. `summary` puts the whole
//! check into words.

use super::*;
use crate::workflows::{Plan, PlanStep};

/// A GitHub step that failed here (the check goes on with the other jobs).
struct StepFailure {
    step: String,
    what: String,
    counts: String,
    note: String,
    block: String,
    hint: Option<String>,
}

/// A step, ready to run.
struct Ready {
    cmd: String,
    folder: PathBuf,
    vars: Vec<(String, String)>,
    /// Its time limit, in seconds.
    timeout: u64,
}

/// A step that stopped: what it printed, and what it's called.
struct Stopped<'a> {
    step: &'a PlanStep,
    /// Its place in the plan.
    at: usize,
    label: String,
    output: proc::Output,
    /// What it printed, without colours.
    out: String,
    /// The same under its name, as the transcript shows it.
    block: String,
}

/// One check of a project, as it goes.
struct PlanRun<'a> {
    dir: &'a Path,
    plan: &'a Plan,
    env: &'a TestEnv<'a>,
    start: Instant,
    /// Tools StowLock installed for checks (its shared Cargo tools).
    tools_root: PathBuf,
    /// What the steps did, one line each.
    done: Vec<String>,
    /// Everything the steps printed.
    transcript: String,
    /// How many steps ran, passed or not.
    ran: usize,
    failures: Vec<StepFailure>,
    failed_jobs: Vec<String>,
    /// Steps that couldn't run here (something missing): (what it needs, how
    /// to get it). The rest still run; GitHub runs these ones.
    cant_run: Vec<(String, Option<String>)>,
    fonts_missing: bool,
    // The job being run. GitHub runs each on its own clean machine, and a
    // failing job doesn't stop the others: here each gets its own fresh home
    // and Python environment, and a failure only stops the rest of its job.
    job: Option<String>,
    home_env: Vec<(String, String)>,
    session_vars: Vec<String>,
    py_env: Vec<(String, String)>,
    /// The project's Python environment comes first (its packages), then the
    /// system's own tools, and StowLock's tools folder only as a fallback, so
    /// a copy StowLock built earlier never hides the version you installed.
    tool_paths: Vec<PathBuf>,
}

/// Run the project's GitHub workflow steps here, as GitHub would.
pub(super) fn run_plan(dir: &Path, plan: &Plan, env: &TestEnv) -> TestResult {
    let tools_root = tools_dir(dir, env);
    // A project whose checks use actionlint: fetched into the tools folder
    // when it isn't installed, so those checks run here too.
    if crate::tools::project_uses_actionlint(dir)
        && proc::which("actionlint").is_none()
        && !tools_root.join("bin").join("actionlint").exists()
    {
        let _ = crate::tools::fetch_actionlint(&tools_root, env.log);
    }
    let mut run = PlanRun {
        dir,
        plan,
        env,
        start: Instant::now(),
        tools_root,
        done: Vec::new(),
        transcript: String::new(),
        ran: 0,
        failures: Vec::new(),
        failed_jobs: Vec::new(),
        cant_run: Vec::new(),
        fonts_missing: false,
        job: None,
        home_env: Vec::new(),
        session_vars: Vec::new(),
        py_env: Vec::new(),
        tool_paths: Vec::new(),
    };
    for (at, step) in plan.steps.iter().enumerate() {
        if !env.only_jobs.is_empty() && !env.only_jobs.contains(&step.job) {
            continue;
        }
        if let Err(stopped) = run.step(at, step) {
            return *stopped;
        }
    }
    run.summary()
}

impl<'a> PlanRun<'a> {
    /// Run one step and note how it went. Err: the whole check stops here.
    fn step(&mut self, at: usize, step: &PlanStep) -> Result<(), Box<TestResult>> {
        if self.job.as_deref() != Some(step.job.as_str()) {
            self.start_job(&step.job);
        }
        if self.failed_jobs.contains(&step.job) {
            self.done.push(format!(
                "Not run: [{}] {} (an earlier step in this job failed)",
                step.job, step.name
            ));
            return Ok(());
        }
        let label = format!("[{}] {}", step.job, step.name);
        let ready = self.prepare(at, step)?;
        let output = match &step.container {
            Some(image) => run_in_container(
                self.dir,
                image,
                &step.run,
                &step.env,
                self.env,
                &label,
                ready.timeout,
            ),
            None => run_step_labelled(
                &ready.folder,
                "bash",
                &["-e", "-o", "pipefail", "-c", &ready.cmd],
                self.env,
                &ready.vars,
                &self.session_vars,
                Some(&label),
                ready.timeout,
            ),
        };
        // A container job names the step it stopped in.
        let label = match (&step.container, output.ok()) {
            (Some(_), false) => crate::workflows::container_step(&output.combined())
                .map(|s| format!("[{}] {s}", step.job))
                .unwrap_or(label),
            _ => label,
        };
        let out = crate::util::strip_ansi(&output.combined());
        let block = format!("$ {label}\n{out}\n");
        self.transcript.push_str(&block);
        if output.cancelled {
            return Err(Box::new(self.finish(
                TestStatus::Cancelled,
                "Cancelled".into(),
                &block,
                None,
            )));
        }
        if output.ok() {
            self.passed(&label, &block);
            return Ok(());
        }
        let stopped = Stopped {
            step,
            at,
            label,
            output,
            out,
            block,
        };
        // Something this step needs isn't on this computer: it can't run here,
        // which isn't the same as the project's tests failing.
        if !self.cant_run_here(&stopped) {
            self.failed(stopped, ready.timeout);
        }
        Ok(())
    }

    /// A clean start for a job: a fresh home, GitHub's fonts, no Python
    /// environment yet.
    fn start_job(&mut self, job: &str) {
        self.job = Some(job.to_string());
        self.py_env.clear();
        self.tool_paths.clear();
        (self.home_env, self.session_vars) = if self.env.clean_home {
            clean_home(self.dir, self.env, job).unwrap_or_default()
        } else {
            Default::default()
        };
        if self.env.github_fonts {
            match github_fonts_conf(self.dir, self.env, Path::new("/usr/share/fonts")) {
                Some(conf) => {
                    self.home_env
                        .push(("FONTCONFIG_FILE".into(), conf.display().to_string()));
                    self.session_vars.push("FONTCONFIG_PATH".into());
                }
                None => self.fonts_missing = true,
            }
        }
    }

    /// The step's command, folder, variables and time limit. Err: StowLock
    /// couldn't make what it needs.
    fn prepare(&mut self, at: usize, step: &PlanStep) -> Result<Ready, Box<TestResult>> {
        let mut cmd = match &self.env.build_cache {
            Some(c) => crate::workflows::use_build_cache(&step.run, c),
            None => step.run.clone(),
        };
        let folder = match &step.workdir {
            Some(w) if !w.contains("..") => self.dir.join(w),
            _ => self.dir.to_path_buf(),
        };
        // The workflow's own limit when it sets one (as GitHub keeps to it);
        // otherwise StowLock's (Settings › Checks › Advanced › Test time limit).
        // A container job runs whole, in one go: an hour at least, unless
        // its workflow says otherwise.
        let mut timeout = match (step.timeout_mins, &step.container) {
            (Some(m), _) => m * 60,
            (None, Some(_)) => self.env.timeout_secs.max(3600),
            (None, None) => self.env.timeout_secs,
        };
        if step.python_deps {
            // pip installs go into StowLock's own environment, never system-wide.
            self.python_env(at, step)?;
            cmd = cmd.replace(" --user", "");
            timeout = timeout.max(900);
        }
        if step.cargo_tools {
            // Cargo tools go into StowLock's own tools folder (built once,
            // then reused by every project); tools you already have are kept.
            let _ = std::fs::create_dir_all(&self.tools_root);
            self.py_env.retain(|(k, _)| k != "CARGO_INSTALL_ROOT");
            self.py_env.push((
                "CARGO_INSTALL_ROOT".into(),
                self.tools_root.display().to_string(),
            ));
            timeout = timeout.max(1800);
        }
        let mut vars = self.home_env.clone();
        vars.extend(step.env.iter().cloned());
        vars.extend(self.py_env.iter().cloned());
        vars.push(("PATH".into(), self.path()));
        Ok(Ready {
            cmd,
            folder,
            vars,
            timeout,
        })
    }

    /// Where the steps look for programs, in order.
    fn path(&self) -> String {
        let system = if self.env.clean_home {
            proc::checks_path()
        } else {
            proc::full_path()
        };
        self.tool_paths
            .iter()
            .map(|p| p.display().to_string())
            .chain([system, self.tools_root.join("bin").display().to_string()])
            .collect::<Vec<_>>()
            .join(":")
    }

    /// The job's own Python environment, made the first time it's needed.
    fn python_env(&mut self, at: usize, step: &PlanStep) -> Result<(), Box<TestResult>> {
        if !self.py_env.is_empty() {
            return Ok(());
        }
        let venv = python_env_dir(self.dir, self.env, &step.job);
        // A fresh environment every check, as on GitHub, so nothing
        // built by an earlier check (an older version of the project)
        // can stand in. pip's download cache keeps this quick.
        let _ = std::fs::remove_dir_all(&venv);
        if !venv.join("bin").join("python").exists() {
            let v = venv.display().to_string();
            let o = run_step_with(self.dir, "python3", &["-m", "venv", &v], self.env, &[]);
            if !o.ok() {
                return Err(Box::new(self.finish(
                    TestStatus::Skipped,
                    format!(
                        "Can't run here: StowLock couldn't make a Python environment for \"{}\" · {}",
                        step.name,
                        self.ran_of(at)
                    ),
                    &format!("$ python3 -m venv\n{}", o.combined()),
                    Some("sudo pacman -S python".into()),
                )));
            }
        }
        self.py_env = vec![
            ("VIRTUAL_ENV".into(), venv.display().to_string()),
            ("PIP_DISABLE_PIP_VERSION_CHECK".into(), "1".into()),
        ];
        self.tool_paths.insert(0, venv.join("bin"));
        Ok(())
    }

    fn passed(&mut self, label: &str, block: &str) {
        self.ran += 1;
        let counts = result_summary(block)
            .map(|c| format!(" · {c}"))
            .unwrap_or_default();
        self.done.push(format!("Passed: {label}{counts}"));
    }

    /// Did the step stop only because something isn't installed here? Then
    /// it's noted as that (with how to get it), not as a failure.
    fn cant_run_here(&mut self, s: &Stopped) -> bool {
        // The step before it that installs things, which only GitHub runs.
        let needs = self.installed_by(s);
        let missing_evidence = stopped_for_missing_tool(&s.out);
        // House Standard: a check script exits 3 when only tools are missing.
        if s.output.code == Some(3) && (s.step.run.contains("check.sh") || missing_evidence) {
            self.script_lists_missing(s, needs);
            return true;
        }
        if s.output.code == Some(127) {
            let tool = missing_command(&s.out).unwrap_or_else(|| "a command it uses".into());
            let (shown, hint) = if tool.contains(' ') {
                (tool, None)
            } else {
                (format!("`{tool}`"), Some(install_hint(&tool)))
            };
            self.note_cant_run(&s.label, shown, "", &[], hint);
            return true;
        }
        // It has to say a tool is missing, and nothing may have failed first.
        if !missing_evidence || real_failure(&s.block) {
            return false;
        }
        let (tool, own_hint) = named_missing_tool(&s.out);
        let Some(sk) = needs else {
            // A project's own script that stops because a tool isn't installed
            // ("shellcheck isn't installed").
            let shown = tool
                .as_ref()
                .map(|t| format!("`{t}`"))
                .unwrap_or_else(|| "a tool it uses".into());
            let counts = result_summary(&s.block)
                .map(|c| format!(", after {c}"))
                .unwrap_or_default();
            let hint = own_hint.or_else(|| tool.as_deref().map(install_hint));
            self.note_cant_run(&s.label, shown, &counts, &[], hint);
            return true;
        };
        let shown = match tool {
            Some(t) => format!("`{t}`"),
            None => format!("what \"{}\" installs on GitHub", sk.name),
        };
        let lines: Vec<String> = crate::logbook::shorten(&s.out)
            .into_iter()
            .filter(|l| crate::logbook::is_missing_line(l))
            .take(3)
            .collect();
        let hint = sk.run.as_ref().map(|r| {
            format!(
                "GitHub installs it with: {}",
                r.lines()
                    .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
                    .unwrap_or(r)
                    .trim()
            )
        });
        self.note_cant_run(&s.label, shown, "", &lines, hint);
        true
    }

    /// The nearest earlier step of the job that installs things and only
    /// runs on GitHub.
    fn installed_by(&self, s: &Stopped) -> Option<&'a crate::workflows::Skipped> {
        self.plan
            .skipped
            .iter()
            .rev()
            .find(|sk| sk.job == s.step.job && sk.is_install() && sk.before <= s.at)
    }

    /// The project's check script said which tools are missing (exit 3).
    fn script_lists_missing(&mut self, s: &Stopped, needs: Option<&crate::workflows::Skipped>) {
        let (tool, own_hint) = named_missing_tool(&s.out);
        let install = pacman_line(&s.out);
        let packages = install.as_deref().map(pacman_packages).unwrap_or_default();
        let said = || s.out.lines().filter(|l| !l.trim().is_empty());
        // The script's own list names tools, never the project's code:
        // keep all of it in the log (and so in bug reports).
        for l in said().take(20) {
            self.env.log.warn("tests", &format!("  {}", l.trim()));
        }
        let shown = match (&tool, needs) {
            _ if !packages.is_empty() => packages
                .iter()
                .map(|p| format!("`{p}`"))
                .collect::<Vec<_>>()
                .join(", "),
            (Some(t), _) => format!("`{t}`"),
            (None, Some(sk)) => format!("what \"{}\" installs on GitHub", sk.name),
            (None, None) => "tools that aren't installed here".to_string(),
        };
        let lines: Vec<String> = said().take(12).map(str::to_string).collect();
        let hint = install
            .or(own_hint)
            .or_else(|| tool.as_deref().map(install_hint));
        self.note_cant_run(&s.label, shown, "", &lines, hint);
    }

    /// Note a step that couldn't run here: what it needs, what it said, and
    /// how to get it.
    fn note_cant_run(
        &mut self,
        label: &str,
        needs: String,
        counts: &str,
        said: &[String],
        hint: Option<String>,
    ) {
        self.done.push(format!(
            "Can't run here: {label} (needs {needs}{counts}; GitHub runs it)"
        ));
        self.done
            .extend(said.iter().map(|l| format!("  {}", l.trim())));
        self.cant_run.push((needs, hint));
    }

    /// The step failed: what happened, the likely cause, and what to do.
    fn failed(&mut self, s: Stopped, timeout: u64) {
        let (block, out) = (&s.block, &s.out);
        let counts = result_summary(block)
            .map(|c| format!(" · {}", with_failed_names(c, block)))
            .unwrap_or_default();
        // Stopped at the workflow's own limit (not raised for installs):
        // GitHub would stop it there too, so that's a real failure.
        let own_limit = s.step.timeout_mins.filter(|m| m * 60 == timeout);
        // Only a failing test can be a font difference (a build or tool
        // problem never is), and only with font-shaped words in the output.
        let fonts = || {
            self.env.github_fonts
                && !self.fonts_missing
                && (!failed_tests(block).is_empty() || some_failed(block))
                && font_related(block)
        };
        let blocked = || self.env.sandbox && self.env.clean_home && crate::sandbox::blocked(block);
        let mut what = "failed".to_string();
        let mut why = "";
        let hint = if let (true, Some(m)) = (s.output.timed_out, own_limit) {
            what = ran_past_workflow_limit(m);
            Some(workflow_limit_hint(m))
        } else if s.output.timed_out {
            what = ran_out_of_time(timeout);
            why = TIME_LIMIT;
            Some(time_limit_hint(timeout))
        } else if blocked() {
            why = SANDBOX_BLOCKED;
            Some("StowLock's sandbox stopped this step, not your project: it tried to write somewhere the sandbox keeps read-only. GitHub's machine allows it, so it will most likely pass there. Re-check without the sandbox to be sure, or push anyway.".to_string())
        } else if fonts() {
            why = FONT_SPECIFIC;
            Some("This looks like a font difference. StowLock ran it with only the fonts GitHub's machine has (DejaVu, Liberation and emoji), so it would fail on GitHub too. The project should bundle its fonts and load them at startup, and let text that might not fit shorten with a tooltip. Copy for AI asks for that.".to_string())
        } else if machine_specific(out, self.dir, self.env) {
            why = MACHINE_SPECIFIC;
            Some("These failures mention things on this computer that GitHub's machine doesn't have, such as a running copy of the app or your home folder. They'll likely pass on GitHub. Quit the running copy and Re-check, or push anyway.".to_string())
        } else {
            // Only mention a skipped install when it could be the cause: tests
            // that ran (and mostly passed) clearly had what they needed.
            let ran_tests =
                result_summary(block).is_some_and(|c| some_passed(&c)) || real_failure(block);
            self.installed_by(&s).filter(|_| !ran_tests).map(|sk| {
                format!(
                    "This step comes after \"{}\", which only runs on GitHub. If it needs what that step installs, it can't pass here.",
                    sk.name
                )
            })
        };
        let note = if why.is_empty() {
            String::new()
        } else {
            format!(" · {why}")
        };
        self.ran += 1;
        self.done.push(format!("Failed: {}", s.label));
        self.failed_jobs.push(s.step.job.clone());
        self.failures.push(StepFailure {
            step: s.step.name.clone(),
            what,
            counts,
            note,
            block: s.block,
            hint,
        });
    }

    // ------------------------------------------------------- in words

    /// The whole check in words, once every step has had its turn.
    fn summary(&self) -> TestResult {
        let jobs = self.jobs_line();
        if let Some(first) = self.failures.first() {
            let blocks: Vec<&str> = self.failures.iter().map(|f| f.block.as_str()).collect();
            // Steps that couldn't run here are said even when another failed.
            let cant = match self.cant_run.len() {
                0 => String::new(),
                n => format!(" · {}", steps_couldnt_run(n)),
            };
            let note = self
                .failures
                .iter()
                .map(|f| f.note.as_str())
                .find(|n| !n.is_empty())
                .unwrap_or("");
            return self.finish(
                TestStatus::Failed,
                format!(
                    "GitHub step \"{}\" {} · {}{}{note}{cant}{jobs}",
                    first.step,
                    first.what,
                    self.ran_of(self.ran),
                    first.counts,
                ),
                &blocks.join("\n"),
                self.failures.iter().find_map(|f| f.hint.clone()),
            );
        }
        let ran = self.ran_of(self.ran);
        let counts = result_summary(&self.transcript)
            .map(|c| format!(" · {c}"))
            .unwrap_or_default();
        if self.cant_run.is_empty() {
            // Steps that only make sense on GitHub's machine (checkout, caches).
            let skipped = match self.plan.skipped.iter().filter(|s| !s.whole_job).count() {
                0 => String::new(),
                n => format!(
                    " · {} only for GitHub's machine",
                    crate::util::count(n, "step")
                ),
            };
            return self.finish(
                TestStatus::Passed,
                format!("Passed: {ran}{skipped}{counts}{jobs}"),
                "",
                None,
            );
        }
        // Everything that could run here passed; a few steps need something this
        // computer doesn't have. That's a pass with a note, not a problem.
        let note = needs_line(self.cant_run.iter().map(|(what, _)| what.as_str()));
        let hint = self.cant_run.iter().find_map(|(_, h)| h.clone());
        let (status, summary) = if self.ran == 0 {
            (
                TestStatus::Skipped,
                format!("Can't run here: {note}{counts}"),
            )
        } else {
            (
                TestStatus::Passed,
                format!("Passed: {ran}{counts} · {note}{jobs}"),
            )
        };
        self.finish(status, summary, "", hint)
    }

    /// "Ran 5 of 7 GitHub steps here · "arch" runs only on GitHub".
    fn ran_of(&self, n: usize) -> String {
        let only = match self.plan.github_only_jobs().as_slice() {
            [] => String::new(),
            [one] => format!(" · \"{one}\" runs only on GitHub"),
            many => format!(" · {} jobs run only on GitHub", many.len()),
        };
        format!("Ran {n} of {} GitHub steps here{only}", self.plan.total())
    }

    /// Each job's result, when there's more than one (" · jobs: test failed,
    /// rust passed"), and a word about missing fonts.
    fn jobs_line(&self) -> String {
        let mut jobs: Vec<&str> = Vec::new();
        for st in &self.plan.steps {
            if !jobs.contains(&st.job.as_str()) {
                jobs.push(&st.job);
            }
        }
        let mut line = String::new();
        if jobs.len() > 1 {
            let each: Vec<String> = jobs
                .iter()
                .map(|j| format!("{j} {}", self.job_state(j)))
                .collect();
            line = format!(" · jobs: {}", each.join(", "));
        }
        if self.fonts_missing {
            line.push_str(" · fonts not limited to GitHub's (install ttf-dejavu)");
        }
        line
    }

    fn job_state(&self, job: &str) -> String {
        let lines = |how: &str| {
            let start = format!("{how}: [{job}]");
            self.done.iter().filter(|d| d.starts_with(&start)).count()
        };
        if self.failed_jobs.iter().any(|f| f == job) {
            "failed".into()
        } else if lines("Passed") > 0 {
            // A step that couldn't run here never counts as passing.
            match lines("Can't run here") {
                0 => "passed".into(),
                n => format!("passed, {}", steps_couldnt_run(n)),
            }
        } else if !self.env.only_jobs.is_empty() && !self.env.only_jobs.iter().any(|o| o == job) {
            "not re-checked".into()
        } else {
            "couldn't run here".into()
        }
    }

    /// The result: the steps' lines, the failing output in short, and what
    /// only GitHub runs.
    fn finish(
        &self,
        status: TestStatus,
        summary: String,
        last: &str,
        hint: Option<String>,
    ) -> TestResult {
        let mut tail = self.done.join("\n");
        if !last.is_empty() {
            if !tail.is_empty() {
                tail.push('\n');
            }
            tail.push_str(&crate::logbook::shorten(last).join("\n"));
        }
        if !self.plan.skipped.is_empty() {
            tail.push_str("\nSkipped on this computer (GitHub only):\n");
            for sk in &self.plan.skipped {
                tail.push_str(&format!("  - {}: {} ({})\n", sk.job, sk.name, sk.why));
            }
        }
        TestResult {
            status,
            summary,
            tail,
            duration: self.start.elapsed(),
            hint,
        }
    }
}

fn steps_couldnt_run(n: usize) -> String {
    format!("{} couldn't run here", crate::util::count(n, "step"))
}

/// What the steps that couldn't run here need, one entry a step:
/// "1 step needs `actionlint`, which isn't installed here · GitHub runs it".
fn needs_line<'n>(each: impl Iterator<Item = &'n str>) -> String {
    let mut needs: Vec<&str> = each.collect();
    let n = needs.len();
    needs.dedup();
    let tail = match needs.as_slice() {
        // It says so itself.
        ["tools that aren't installed here"] => "",
        // One step can need several ("`foo`, `bar`").
        [one] if !one.contains("`, `") => ", which isn't installed here",
        _ => ", which aren't installed here",
    };
    format!(
        "{} {} {}{tail} · GitHub runs {}",
        crate::util::count(n, "step"),
        if n == 1 { "needs" } else { "need" },
        needs.join(", "),
        if n == 1 { "it" } else { "them" }
    )
}

#[cfg(test)]
mod tests {
    use super::needs_line;

    #[test]
    fn what_steps_need_reads_right() {
        let say = |each: &[&str]| needs_line(each.iter().copied());
        assert_eq!(
            say(&["`foo`"]),
            "1 step needs `foo`, which isn't installed here · GitHub runs it"
        );
        assert_eq!(
            say(&["`foo`, `bar`"]),
            "1 step needs `foo`, `bar`, which aren't installed here · GitHub runs it"
        );
        assert_eq!(
            say(&["`foo`", "`foo`"]),
            "2 steps need `foo`, which isn't installed here · GitHub runs them"
        );
        assert_eq!(
            say(&["tools that aren't installed here"]),
            "1 step needs tools that aren't installed here · GitHub runs it"
        );
    }
}
