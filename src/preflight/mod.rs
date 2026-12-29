// SPDX-License-Identifier: GPL-3.0-or-later
//! Pre-flight tests: build/test commands per stack, with a timeout, cancel,
//! graceful handling of missing toolchains and dependencies, and a cleaned
//! environment (token-like variables removed) unless the user allows it.

use crate::detect::Stack;
use crate::logbook::Logger;
use crate::proc::{self, Opts, Output};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod env;
mod fonts;
mod lang;
mod plan;
mod results;
#[cfg(test)]
mod tests;
mod tools;
mod workflow;

use env::*;
pub use fonts::*;
use lang::*;
use plan::*;
pub use results::*;
pub use tools::*;
use workflow::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestStatus {
    Passed,
    Failed,
    Skipped,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct TestResult {
    pub status: TestStatus,
    pub summary: String,
    /// Output with build progress collapsed and failure lines kept.
    pub tail: String,
    pub duration: Duration,
    pub hint: Option<String>,
}

impl TestResult {
    fn skipped(summary: &str, hint: Option<&str>) -> Self {
        TestResult {
            status: TestStatus::Skipped,
            summary: summary.into(),
            tail: String::new(),
            duration: Duration::ZERO,
            hint: hint.map(|s| s.into()),
        }
    }
    #[cfg(test)]
    pub fn passed_or_skipped(&self) -> bool {
        matches!(self.status, TestStatus::Passed | TestStatus::Skipped)
    }
}

pub struct TestEnv<'a> {
    pub timeout_secs: u64,
    pub cancel: Arc<AtomicBool>,
    pub pass_env: bool,
    pub log: &'a Logger,
    /// Where build files are kept between checks of the same project, so a
    /// second check doesn't rebuild everything. None = the project's own folder.
    pub build_cache: Option<PathBuf>,
    /// Run the project's own GitHub workflow steps when it has them.
    pub match_github: bool,
    /// Run the GitHub workflows exactly, with act (needs act and Docker).
    pub exact: bool,
    /// Run GitHub steps in a fresh home folder without the desktop session,
    /// like GitHub's clean machine (tool caches are kept).
    pub clean_home: bool,
    /// Run GitHub steps with only the fonts GitHub's machine has (DejaVu),
    /// so text that only fits with this computer's fonts fails here too.
    pub github_fonts: bool,
    /// Run steps in a bubblewrap sandbox (with clean_home, when available).
    pub sandbox: bool,
    /// With the sandbox: no network at all.
    pub offline: bool,
    /// Run only these workflow jobs (empty = all): "Re-check this job".
    pub only_jobs: Vec<String>,
    /// Run jobs that use a container here, with podman.
    pub containers: bool,
}

/// Can container jobs run here (podman installed)?
pub fn containers_available() -> bool {
    proc::which("podman").is_some()
}

/// Added to a test summary when the failures look specific to this computer.
pub const MACHINE_SPECIFIC: &str = "looks specific to this computer";
/// In a summary: StowLock stopped a step at its time limit (nothing failed).
pub const TIME_LIMIT: &str = "stopped at StowLock's time limit, nothing had failed";

/// How a step that ran past its time limit is described.
pub fn ran_out_of_time(secs: u64) -> String {
    format!(
        "ran past StowLock's {} limit",
        crate::clock::took(u128::from(secs) * 1000)
    )
}

/// What to do about a step stopped at its time limit.
pub fn time_limit_hint(secs: u64) -> String {
    format!(
        "StowLock stopped this step after {}, its time limit for a step (Settings › Checks › Advanced › Test time limit), and nothing in it had failed. GitHub gives a step up to 6 hours, so it will most likely pass there. Allow more time and Re-check, or push anyway.",
        crate::clock::took(u128::from(secs) * 1000)
    )
}
/// How a step that ran past its workflow's own `timeout-minutes` is described.
pub fn ran_past_workflow_limit(mins: u64) -> String {
    format!("ran past its workflow's {mins} min limit (timeout-minutes)")
}

/// What to do about a step stopped at its workflow's own limit: GitHub
/// stops it there too, so this one is the project's to fix.
pub fn workflow_limit_hint(mins: u64) -> String {
    format!(
        "The workflow gives this step {mins} min (timeout-minutes), and GitHub stops it there too, so it will most likely fail on GitHub as well. Raise timeout-minutes in the workflow, or make the step quicker."
    )
}

/// Added to a test summary when the failures look like a font difference.
pub const FONT_SPECIFIC: &str = "looks like a font difference";
/// Added when StowLock's sandbox, not the project, stopped a step.
pub const SANDBOX_BLOCKED: &str = "StowLock's sandbox stopped it";

pub fn run_tests(dir: &Path, stack: Stack, env: &TestEnv) -> TestResult {
    // Builds go to StowLock's cache, but scripts often run
    // ./target/release/<app> (as on GitHub, where the build is in ./target).
    // While the check runs, ./target points at the cache; it's removed after,
    // so it's never committed. A real ./target of your own is used as is.
    let own_target = dir.join("target");
    let real_target = own_target.is_dir() && !own_target.is_symlink();
    let local = TestEnv {
        timeout_secs: env.timeout_secs,
        cancel: env.cancel.clone(),
        pass_env: env.pass_env,
        log: env.log,
        build_cache: env.build_cache.clone().filter(|_| !real_target),
        match_github: env.match_github,
        exact: env.exact,
        clean_home: env.clean_home,
        github_fonts: env.github_fonts,
        sandbox: env.sandbox,
        offline: env.offline,
        only_jobs: env.only_jobs.clone(),
        containers: env.containers,
    };
    let _link = local
        .build_cache
        .as_ref()
        .and_then(|c| TargetLink::make(dir, c));
    let _settings = CargoSettingsGuard::new(&local);
    run_tests_inner(dir, stack, &local)
}

/// `./target` pointing at the build cache for the length of a check.
struct TargetLink(PathBuf);

impl TargetLink {
    fn make(dir: &Path, cache: &Path) -> Option<Self> {
        let link = dir.join("target");
        if link.is_symlink() {
            // Left from a check that was stopped: replace it.
            std::fs::remove_file(&link).ok()?;
        } else if link.exists() {
            return None;
        }
        std::fs::create_dir_all(cache).ok()?;
        std::os::unix::fs::symlink(cache, &link).ok()?;
        Self::exclude(dir, true);
        Some(TargetLink(link))
    }

    /// `target/` in a .gitignore matches a folder but not this link, so git
    /// is told to leave the link alone while it exists.
    fn exclude(dir: &Path, on: bool) {
        // (A pattern can't carry a comment on its own line, hence two lines.)
        const MARK: &str = "# StowLock: build cache link, only while checks run";
        let file = dir.join(".git").join("info").join("exclude");
        if !dir.join(".git").is_dir() {
            return;
        }
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let mut lines: Vec<&str> = Vec::new();
        let mut skip = false;
        for l in old.lines() {
            if l == MARK {
                skip = true;
            } else if skip && l == "/target" {
                skip = false;
            } else {
                skip = false;
                lines.push(l);
            }
        }
        if on {
            lines.extend([MARK, "/target"]);
        }
        let mut new = lines.join("\n");
        if !new.is_empty() {
            new.push('\n');
        }
        if new != old {
            if let Some(p) = file.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            let _ = std::fs::write(&file, new);
        }
    }
}

impl Drop for TargetLink {
    fn drop(&mut self) {
        if self.0.is_symlink() {
            let _ = std::fs::remove_file(&self.0);
        }
        if let Some(dir) = self.0.parent() {
            Self::exclude(dir, false);
        }
    }
}

fn run_tests_inner(dir: &Path, stack: Stack, env: &TestEnv) -> TestResult {
    if env.exact {
        if let Some(r) = run_with_act(dir, env) {
            return r;
        }
    }
    if env.match_github {
        let plan = crate::workflows::plan_with(dir, env.containers && containers_available());
        if let Some(plan) = &plan {
            if !plan.steps.is_empty() {
                return run_plan(dir, plan, env);
            }
        }
        // Nothing in the workflows can run here, but the project has its own
        // check script (the House Standard): run that.
        if dir.join("scripts").join("check.sh").is_file() {
            let mut p = plan.unwrap_or_default();
            p.steps.push(crate::workflows::PlanStep {
                job: "check.sh".into(),
                name: "scripts/check.sh".into(),
                run: "sh scripts/check.sh".into(),
                python_deps: false,
                cargo_tools: false,
                env: Vec::new(),
                workdir: None,
                container: None,
                timeout_mins: None,
            });
            return run_plan(dir, &p, env);
        }
        if let Some(plan) = &plan {
            if !plan.skipped.is_empty() {
                let start = Instant::now();
                let mut tail = String::from("Every workflow step needs GitHub:\n");
                for sk in &plan.skipped {
                    tail.push_str(&format!("  - {}: {} ({})\n", sk.job, sk.name, sk.why));
                }
                return TestResult {
                    status: TestStatus::Skipped,
                    summary: format!(
                        "Can't run here: all {} GitHub steps need GitHub; GitHub runs them",
                        plan.skipped.len()
                    ),
                    tail,
                    duration: start.elapsed(),
                    hint: None,
                };
            }
        }
    }
    let start = Instant::now();
    let mut transcript = String::new();
    let finish = |status: TestStatus, summary: String, transcript: &str| TestResult {
        status,
        summary,
        tail: crate::logbook::shorten(transcript).join("\n"),
        duration: start.elapsed(),
        hint: None,
    };
    let mut steps: Vec<(String, Vec<String>)> = Vec::new();
    match stack {
        Stack::Rust => {
            if proc::which("cargo").is_none() {
                return missing("cargo", "rust");
            }
            steps.push(("cargo".into(), vec!["check".into()]));
            steps.push(("cargo".into(), vec!["test".into(), "--no-fail-fast".into()]));
        }
        Stack::Node => {
            if proc::which("npm").is_none() {
                return missing("npm", "nodejs npm");
            }
            if !dir.join("node_modules").exists() {
                if dir.join("package-lock.json").is_file() {
                    steps.push((
                        "npm".into(),
                        vec![
                            "ci".into(),
                            "--ignore-scripts".into(),
                            "--no-audit".into(),
                            "--no-fund".into(),
                        ],
                    ));
                } else {
                    steps.push((
                        "npm".into(),
                        vec![
                            "install".into(),
                            "--ignore-scripts".into(),
                            "--no-audit".into(),
                            "--no-fund".into(),
                        ],
                    ));
                }
            }
            let pkg = std::fs::read_to_string(dir.join("package.json")).unwrap_or_default();
            let v: serde_json::Value = serde_json::from_str(&pkg).unwrap_or_default();
            let test_script = v
                .get("scripts")
                .and_then(|s| s.get("test"))
                .and_then(|t| t.as_str())
                .unwrap_or("");
            if !test_script.is_empty() && !test_script.contains("no test specified") {
                steps.push(("npm".into(), vec!["test".into()]));
            } else if dir.join("tsconfig.json").is_file() {
                steps.push((
                    "npx".into(),
                    vec!["--no-install".into(), "tsc".into(), "--noEmit".into()],
                ));
            } else if steps.is_empty() {
                return TestResult::skipped("Skipped: no test script in package.json", None);
            }
        }
        Stack::Python => {
            if proc::which("python3").is_none() {
                return missing("python3", "python");
            }
            steps.push((
                "python3".into(),
                vec!["-m".into(), "compileall".into(), "-q".into(), ".".into()],
            ));
            let has_pytest = proc::run(
                "python3",
                &["-m", "pytest", "--version"],
                &Opts::default_timeout(),
            )
            .ok();
            if has_pytest {
                steps.push((
                    "python3".into(),
                    vec!["-m".into(), "pytest".into(), "-q".into()],
                ));
            }
        }
        Stack::Go => {
            if proc::which("go").is_none() {
                return missing("go", "go");
            }
            steps.push(("go".into(), vec!["vet".into(), "./...".into()]));
            steps.push(("go".into(), vec!["test".into(), "./...".into()]));
        }
        Stack::Other => {
            return TestResult::skipped(
                "Skipped: no built-in checks for this kind of project",
                Some("StowLock didn't recognise the language from the project's files. If the project has a GitHub workflow, its steps run as the checks."),
            )
        }
        _ => return run_lang(dir, stack, env),
    }
    let mut ran = Vec::new();
    for (prog, args) in &steps {
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let o = run_step(dir, prog, &refs, env);
        transcript.push_str(&format!("$ {}\n{}\n", o.command_line(), o.combined()));
        ran.push(o.command_line());
        if o.cancelled {
            return finish(TestStatus::Cancelled, "Cancelled".into(), &transcript);
        }
        // pytest exit 5 = no tests collected: the syntax check still passed.
        let pytest_empty =
            prog == "python3" && args.contains(&"pytest".to_string()) && o.code == Some(5);
        if pytest_empty {
            continue;
        }
        if prog == "npx" && !o.ok() && o.combined().contains("could not determine executable") {
            let mut r = finish(
                TestStatus::Skipped,
                "Skipped: TypeScript isn't installed in this project".into(),
                &transcript,
            );
            r.hint = Some("npm install --save-dev typescript".into());
            return r;
        }
        if !o.ok() {
            let what = if o.timed_out {
                format!("{} · {TIME_LIMIT}", ran_out_of_time(env.timeout_secs))
            } else {
                "failed".to_string()
            };
            let counts = result_summary(&transcript)
                .map(|c| format!(" · {}", with_failed_names(c, &transcript)))
                .unwrap_or_default();
            return finish(
                TestStatus::Failed,
                format!("{} {what}{counts}", o.command_line()),
                &transcript,
            );
        }
    }
    let counts = result_summary(&transcript)
        .map(|c| format!(" · {c}"))
        .unwrap_or_default();
    finish(
        TestStatus::Passed,
        format!("Passed: {}{counts}", ran.join(", ")),
        &transcript,
    )
}
