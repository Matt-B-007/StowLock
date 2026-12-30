// SPDX-License-Identifier: GPL-3.0-or-later
//! The log: structured entries in memory, mirrored to `stowlock.log`
//! (1 MB cap, one old file kept). Secrets are redacted at write time.
//! Also records the step timeline of the latest run for bug reports.

use crate::secrets::redact_secrets;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub time: String,
    pub level: Level,
    pub stage: String,
    pub message: String,
    /// The project the line is about ("" = StowLock itself).
    #[serde(default)]
    pub project: String,
}

impl LogEntry {
    pub fn line(&self) -> String {
        let lvl = match self.level {
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        };
        format!("{} {lvl:<5} [{}] {}", self.time, self.stage, self.message)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepStatus {
    Running,
    Passed,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Step {
    pub name: String,
    pub status: StepStatus,
    pub millis: u128,
    pub detail: String,
    /// When it began (seconds since 1970), so a report made while it's
    /// running can say how long so far.
    #[serde(default)]
    pub began: Option<i64>,
}

/// One run of the pipeline (stage + push, or an Archive Only), for reports.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Run {
    /// The project this run is for ("" = not tied to one).
    #[serde(default)]
    pub project: String,
    pub label: String,
    pub started: String,
    pub steps: Vec<Step>,
}

/// Progress lines that only add noise to the log (build tools).
fn is_progress(line: &str) -> bool {
    let t = line.trim_start();
    const WORDS: [&str; 12] = [
        "Compiling ",
        "Downloading ",
        "Downloaded ",
        "Checking ",
        "Fresh ",
        "Installing ",
        "Updating ",
        "Locking ",
        "Adding ",
        "Blocking ",
        "Building ",
        "Documenting ",
    ];
    WORDS.iter().any(|w| t.starts_with(w))
}

/// Lines worth keeping however long the output is (results, failures).
pub(crate) fn is_important(line: &str) -> bool {
    let l = line.trim().to_ascii_lowercase();
    // A passing test is never important, even if its name says "failed".
    if l.ends_with("... ok") || l.ends_with(" ok") && l.starts_with("test ") {
        return false;
    }
    // A failed GitHub job's heading ("== Debian 13"), where several failed.
    if line.starts_with("== ") && !line.contains('\t') {
        return true;
    }
    l.contains("test result")
        || l.contains("error")
        || l.contains("warning:")
        || l.contains("failed")
        || l.contains("panicked")
        || l.starts_with("---- ")
        || l.starts_with("failures:")
        || l.contains(" passed")
        || l.starts_with("tests:")
        || l.starts_with("ok ")
        || l.starts_with("fail")
        || is_failure_message(&l)
}

/// Something the project needs isn't on this computer. These lines name a
/// tool, module or library, never the project's own code, so reports keep them.
pub(crate) fn is_missing_line(l: &str) -> bool {
    let l = l.to_ascii_lowercase();
    l.contains("command not found")
        || l.contains("is needed (found")
        || l.contains("found: none")
        || l.contains("missing tool")
        || l.contains("tools missing")
        || l.contains("sudo pacman -s")
        || l.contains("could not choose a version")
        || l.contains("no default toolchain")
        || l.contains("isn't installed")
        || l.contains("is not installed")
        || l.contains("no such command")
        || l.contains("no module named")
        || l.contains("modulenotfounderror")
        || l.contains("cannot open shared object file")
        || l.contains("missing librar")
        // Packages: makepkg, pacman, apt, dnf, pkg-config.
        || l.contains("missing dependencies")
        || l.contains("target not found")
        || l.contains("unable to locate package")
        || l.contains("unmet dependencies")
        || l.contains("but it is not installable")
        || l.contains("no match for argument")
        || l.contains("nothing provides")
        || l.contains("in the pkg-config search path")
        || (l.contains("not found") && l.contains("no such file"))
}

/// The lines that say *what* failed: assertion messages and their values.
fn is_failure_message(l: &str) -> bool {
    is_missing_line(l)
        || l.starts_with("assertion")
        || l.starts_with("left:")
        || l.starts_with("right:")
        || l.starts_with("e  ")
        || l.starts_with("expected")
        || l.starts_with("received")
        || l.contains("_test.go:")
        || l.starts_with("--- fail")
}

/// A line that means something went wrong (logged as a warning). Passing
/// results such as "test result: ok" are kept, but as normal lines.
pub(crate) fn is_failure_line(line: &str) -> bool {
    let l = line.trim().to_ascii_lowercase();
    if l.ends_with("... ok") || l.starts_with("test result: ok") {
        return false;
    }
    (l.contains("failed") && !l.contains(" 0 failed"))
        || l.contains("panicked")
        || l.contains("error")
        || l.starts_with("---- ")
        || l.starts_with("failures:")
        || is_failure_message(&l)
}

/// Which lines to keep from test output: the important ones, plus up to four
/// lines after each "panicked at" (the message saying what went wrong).
pub(crate) fn mark_important(lines: &[&str]) -> Vec<bool> {
    let mut keep = vec![false; lines.len()];
    let mut after_panic = 0usize;
    // Gradle's "* What went wrong:" and "* Where:" sections hold the reason
    // (the lines under them rarely say "error"): kept up to the next "* ".
    let mut in_reason = 0usize;
    // "==> Missing dependencies:", then a "  -> name" line for each: the
    // names are the whole point.
    let mut names = false;
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        if t.is_empty() {
            after_panic = 0;
        }
        if t.starts_with("* ") {
            in_reason = 0;
        }
        if t.starts_with("* What went wrong") || t.starts_with("* Where:") {
            in_reason = 12;
            keep[i] = true;
        } else if in_reason > 0 && !t.is_empty() {
            keep[i] = true;
            in_reason -= 1;
        }
        if names && t.starts_with("-> ") {
            keep[i] = true;
        } else {
            names = t.to_ascii_lowercase().ends_with("missing dependencies:");
        }
        if is_important(t) || (after_panic > 0 && !t.is_empty()) {
            keep[i] = true;
        }
        if t.contains("panicked at") {
            after_panic = 4;
        } else {
            after_panic = after_panic.saturating_sub(1);
        }
        // A check script's own verdict ("Check failed: the release build
        // fails its quick self-test") usually comes right after the reason:
        // keep the few lines before it too.
        if is_verdict(t) {
            for k in keep.iter_mut().take(i).skip(i.saturating_sub(8)) {
                *k = true;
            }
        }
    }
    keep
}

/// Each line's message alone: GitHub's log lines start with
/// "job\tstep\ttime", and its own markers ("##[error]").
pub fn messages(log: &str) -> Vec<String> {
    log.lines()
        .map(|l| {
            let m = l.rsplit('\t').next().unwrap_or(l);
            // "2026-11-27T12:00:00.1234567Z message"
            let m = match m.split_once(' ') {
                Some((t, rest)) if t.len() > 20 && t.ends_with('Z') && t.contains('T') => rest,
                _ => m,
            };
            // GitHub's own markers: "##[error]Process completed…".
            m.strip_prefix("##[error]")
                .or_else(|| m.strip_prefix("##[warning]"))
                .unwrap_or(m)
                .to_string()
        })
        .collect()
}

/// The lines that matter in a long log (errors, failures and the lines just
/// before a verdict), at most `max`, newest kept. GitHub's log lines start
/// with "job\tstep\ttime": only the message is kept.
pub fn key_lines(log: &str, max: usize) -> Vec<String> {
    let owned = messages(log);
    let msgs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let keep = mark_important(&msgs);
    let picked: Vec<String> = msgs
        .iter()
        .zip(keep)
        .filter(|(l, k)| *k && !l.trim().is_empty())
        .map(|(l, _)| l.trim_end().to_string())
        .collect();
    let skip = picked.len().saturating_sub(max);
    picked.into_iter().skip(skip).collect()
}

/// A check script's closing "this failed" line.
fn is_verdict(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    l.starts_with("check failed")
        || l.starts_with("failed:")
        || l.starts_with("error: process completed")
        || l.contains("self-test failed")
        || l.contains("fails its")
}

/// Shorten long command output for the log: build progress lines collapse
/// into one summary line, then the first 10 and last 30 lines are kept,
/// plus any result or error lines in between.
pub fn shorten(text: &str) -> Vec<String> {
    let mut progress = 0usize;
    let mut rest: Vec<&str> = Vec::new();
    for l in text.lines() {
        if is_progress(l) {
            progress += 1;
        } else {
            rest.push(l);
        }
    }
    let mut out = Vec::new();
    if progress > 0 {
        out.push(format!(
            "[{progress} build progress line{} hidden]",
            if progress == 1 { "" } else { "s" }
        ));
    }
    if rest.len() <= 40 {
        out.extend(rest.iter().map(|s| s.to_string()));
        return out;
    }
    out.extend(rest[..10].iter().map(|s| s.to_string()));
    let middle = &rest[10..rest.len() - 30];
    let marks = mark_important(middle);
    let kept: Vec<&&str> = middle
        .iter()
        .zip(marks)
        .filter(|(_, k)| *k)
        .map(|(l, _)| l)
        .take(40)
        .collect();
    out.push(format!(
        "[{} line{} hidden]",
        middle.len() - kept.len(),
        if middle.len() - kept.len() == 1 {
            ""
        } else {
            "s"
        }
    ));
    out.extend(kept.into_iter().map(|s| s.to_string()));
    out.extend(rest[rest.len() - 30..].iter().map(|s| s.to_string()));
    out
}

#[derive(Default)]
struct Inner {
    entries: VecDeque<LogEntry>,
    /// Goes up whenever the entries change (so the window can tell when to
    /// redo the lines it shows).
    version: u64,
    file: Option<PathBuf>,
    runs: VecDeque<Run>,
    /// The latest failing command of each project (project, command, exit
    /// code), newest last: one project's failure never shows in another's
    /// bug report.
    failing: Vec<(String, String, Option<i32>)>,
}

#[derive(Clone, Default)]
pub struct Logger {
    inner: Arc<Mutex<Inner>>,
    /// Lines and runs from this copy belong to this project.
    project: Option<Arc<str>>,
}

const MAX_ENTRIES: usize = 3000;
/// Runs kept for each project.
const RUNS_EACH: usize = 3;

/// Add a run, then drop that project's oldest beyond `RUNS_EACH`.
fn push_run(runs: &mut VecDeque<Run>, project: String, label: &str) {
    runs.push_back(Run {
        project: project.clone(),
        label: label.to_string(),
        started: chrono::Local::now().format("%H:%M").to_string(),
        steps: Vec::new(),
    });
    while runs.iter().filter(|r| r.project == project).count() > RUNS_EACH {
        if let Some(i) = runs.iter().position(|r| r.project == project) {
            runs.remove(i);
        }
    }
    // Every project's runs together stay bounded too.
    while runs.len() > RUNS_EACH * 12 {
        runs.pop_front();
    }
}
const MAX_FILE: u64 = 1024 * 1024;

impl Logger {
    pub fn new(file: Option<PathBuf>) -> Self {
        let l = Logger::default();
        l.inner.lock().unwrap().file = file;
        l
    }

    /// A copy whose lines and runs are marked as this project's, so two
    /// projects checked at once don't mix in the log or in bug reports.
    pub fn for_project(&self, slug: &str) -> Logger {
        Logger {
            inner: self.inner.clone(),
            project: (!slug.is_empty()).then(|| Arc::from(slug)),
        }
    }

    fn project(&self) -> String {
        self.project.as_deref().unwrap_or("").to_string()
    }

    pub fn log(&self, level: Level, stage: &str, message: &str) {
        let entry = LogEntry {
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            level,
            stage: stage.to_string(),
            message: redact_secrets(message),
            project: self.project(),
        };
        let mut g = self.inner.lock().unwrap();
        if let Some(path) = g.file.clone() {
            if std::fs::metadata(&path)
                .map(|m| m.len() > MAX_FILE)
                .unwrap_or(false)
            {
                let _ = std::fs::rename(&path, path.with_extension("log.old"));
            }
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = f.set_permissions(std::fs::Permissions::from_mode(0o600));
                let date = chrono::Local::now().format("%Y-%m-%d");
                let tag = if entry.project.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", entry.project)
                };
                let _ = writeln!(f, "{date} {}{tag}", entry.line());
            }
        }
        g.entries.push_back(entry);
        g.version += 1;
        while g.entries.len() > MAX_ENTRIES {
            g.entries.pop_front();
        }
    }

    pub fn info(&self, stage: &str, m: &str) {
        self.log(Level::Info, stage, m)
    }
    pub fn warn(&self, stage: &str, m: &str) {
        self.log(Level::Warn, stage, m)
    }
    pub fn error(&self, stage: &str, m: &str) {
        self.log(Level::Error, stage, m)
    }

    /// Log a finished command: the command line, then its output (trimmed).
    /// Log a command under a readable name (a GitHub step's name instead of
    /// its whole script).
    pub fn command_as(&self, stage: &str, label: &str, out: &crate::proc::Output) {
        let mut o = out.clone();
        o.program = label.to_string();
        o.args.clear();
        self.command(stage, &o);
    }

    pub fn command(&self, stage: &str, out: &crate::proc::Output) {
        let lvl = if out.ok() { Level::Info } else { Level::Warn };
        self.log(
            lvl,
            stage,
            &format!(
                "$ {}  ({}, {})",
                out.command_line(),
                out.ending(),
                crate::clock::took(out.duration.as_millis())
            ),
        );
        let text = crate::util::strip_ansi(&out.combined());
        if !text.is_empty() {
            for l in shorten(&text) {
                // Only failure lines are warnings; the rest is normal output.
                let line_lvl = if !out.ok() && is_failure_line(&l) {
                    Level::Warn
                } else {
                    Level::Info
                };
                self.log(line_lvl, stage, &format!("  {l}"));
            }
        }
        if !out.ok() {
            let me = self.project();
            let mut g = self.inner.lock().unwrap();
            g.failing.retain(|(p, _, _)| *p != me);
            g.failing.push((me, out.command_line(), out.code));
        }
    }

    pub fn entries(&self) -> Vec<LogEntry> {
        self.inner.lock().unwrap().entries.iter().cloned().collect()
    }

    /// Changes whenever a line is added or the log is cleared.
    pub fn version(&self) -> u64 {
        self.inner.lock().unwrap().version
    }

    /// The last `n` entries that pass `keep`, oldest first (copies only those).
    pub fn recent(&self, n: usize, keep: impl Fn(&LogEntry) -> bool) -> Vec<LogEntry> {
        let g = self.inner.lock().unwrap();
        let mut v: Vec<LogEntry> = g
            .entries
            .iter()
            .rev()
            .filter(|e| keep(e))
            .take(n)
            .cloned()
            .collect();
        v.reverse();
        v
    }

    pub fn last_lines(&self, n: usize) -> Vec<String> {
        let g = self.inner.lock().unwrap();
        let start = g.entries.len().saturating_sub(n);
        g.entries.iter().skip(start).map(|e| e.line()).collect()
    }

    pub fn text(&self) -> String {
        self.entries()
            .iter()
            .map(|e| e.line())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn clear(&self) {
        let mut g = self.inner.lock().unwrap();
        g.entries.clear();
        g.version += 1;
    }

    // ----- step timeline of the latest run -----

    /// Start a new run (the last 3 of each project are kept for bug reports).
    pub fn begin_run(&self, label: &str) {
        let me = self.project();
        let mut g = self.inner.lock().unwrap();
        // This project's run that never got a step (e.g. a stage that was
        // replaced by a push straight away) is reused instead of leaving an
        // empty entry. Another project's empty run is left alone: with
        // several zips loaded at once each one gets its own.
        if let Some(last) = g.runs.iter_mut().rev().find(|r| r.project == me) {
            if last.steps.is_empty() {
                last.label = label.to_string();
                last.started = chrono::Local::now().format("%H:%M").to_string();
                g.failing.retain(|(p, _, _)| *p != me);
                return;
            }
        }
        g.failing.retain(|(p, _, _)| *p != me);
        push_run(&mut g.runs, me, label);
    }

    /// Rename the current run (e.g. once a push adds a version).
    pub fn set_run_label(&self, label: &str) {
        let me = self.project();
        let mut g = self.inner.lock().unwrap();
        if let Some(r) = g
            .runs
            .iter_mut()
            .rev()
            .find(|r| r.project == me || me.is_empty())
        {
            r.label = label.to_string();
        }
    }

    pub fn step(&self, name: &str, status: StepStatus, millis: u128, detail: &str) {
        let me = self.project();
        let mut g = self.inner.lock().unwrap();
        // This project's latest run (another project's may have started
        // since). A project without one gets its own, never another's.
        let i = match g
            .runs
            .iter()
            .rposition(|r| r.project == me || me.is_empty())
        {
            Some(i) => i,
            None => {
                push_run(&mut g.runs, me, "Run");
                g.runs.len() - 1
            }
        };
        let run = &mut g.runs[i];
        let now = chrono::Utc::now().timestamp();
        if let Some(s) = run.steps.iter_mut().find(|s| s.name == name) {
            if status == StepStatus::Running && s.status != StepStatus::Running {
                s.began = Some(now);
            }
            s.status = status;
            s.millis = millis;
            s.detail = redact_secrets(detail);
        } else {
            run.steps.push(Step {
                name: name.into(),
                status,
                millis,
                detail: redact_secrets(detail),
                began: (status == StepStatus::Running).then_some(now),
            });
        }
    }

    /// Steps of this project's current run.
    pub fn steps(&self) -> Vec<Step> {
        let me = self.project();
        self.inner
            .lock()
            .unwrap()
            .runs
            .iter()
            .rev()
            .find(|r| r.project == me || me.is_empty())
            .map(|r| r.steps.clone())
            .unwrap_or_default()
    }

    /// The last runs (up to 3 per project), oldest first.
    pub fn runs(&self) -> Vec<Run> {
        self.inner.lock().unwrap().runs.iter().cloned().collect()
    }

    /// Warnings and errors among the last `n` entries, and the latest lines.
    pub fn report_lines(&self, problems: usize, latest: usize) -> (Vec<String>, Vec<String>) {
        self.report_lines_for(None, problems, latest)
    }

    /// The same, for one project's lines and StowLock's own (`only`), or
    /// every line (None).
    pub fn report_lines_for(
        &self,
        only: Option<&str>,
        problems: usize,
        latest: usize,
    ) -> (Vec<String>, Vec<String>) {
        let g = self.inner.lock().unwrap();
        let mine: Vec<&LogEntry> = g
            .entries
            .iter()
            .filter(|e| only.is_none_or(|p| e.project.is_empty() || e.project == p))
            .collect();
        let p: Vec<String> = mine
            .iter()
            .filter(|e| e.level != Level::Info)
            .map(|e| e.line())
            .collect();
        let p = p[p.len().saturating_sub(problems)..].to_vec();
        let start = mine.len().saturating_sub(latest);
        (p, mine.iter().skip(start).map(|e| e.line()).collect())
    }

    /// The runs of one project (and runs not tied to one).
    pub fn runs_for(&self, only: Option<&str>) -> Vec<Run> {
        self.inner
            .lock()
            .unwrap()
            .runs
            .iter()
            .filter(|r| only.is_none_or(|p| r.project.is_empty() || r.project == p))
            .cloned()
            .collect()
    }

    /// The latest failing command of any project.
    pub fn failing_command(&self) -> Option<(String, Option<i32>)> {
        self.failing_command_for(None)
    }

    /// The latest failing command of one project (as `runs_for` picks runs).
    pub fn failing_command_for(&self, only: Option<&str>) -> Option<(String, Option<i32>)> {
        self.inner
            .lock()
            .unwrap()
            .failing
            .iter()
            .rev()
            .find(|(p, _, _)| only.is_none_or(|o| p.is_empty() || p == o))
            .map(|(_, c, code)| (c.clone(), *code))
    }
}

#[cfg(test)]
mod tests {

    /// One project's failing command never shows in another's bug report
    /// (two zips checked side by side).
    #[test]
    fn a_failing_command_belongs_to_its_project() {
        let log = Logger::new(None);
        let (one, two) = (log.for_project("one"), log.for_project("two"));
        let failed = |cmd: &str| crate::proc::Output {
            program: cmd.into(),
            args: vec![],
            code: Some(1),
            stdout: String::new(),
            stderr: String::new(),
            timed_out: false,
            cancelled: false,
            duration: std::time::Duration::ZERO,
        };
        one.begin_run("Stage one");
        two.begin_run("Stage two");
        two.command("tests", &failed("two-tests"));
        assert_eq!(log.failing_command_for(Some("one")), None);
        assert_eq!(
            log.failing_command_for(Some("two")).map(|c| c.0).as_deref(),
            Some("two-tests")
        );
        one.command("tests", &failed("one-tests"));
        assert_eq!(
            log.failing_command_for(Some("one")).map(|c| c.0).as_deref(),
            Some("one-tests")
        );
        assert_eq!(
            log.failing_command_for(Some("two")).map(|c| c.0).as_deref(),
            Some("two-tests")
        );
        // A new run of one clears only its own.
        one.begin_run("Stage one again");
        assert_eq!(log.failing_command_for(Some("one")), None);
        assert!(log.failing_command_for(Some("two")).is_some());
    }

    use super::*;

    #[test]
    fn githubs_log_is_boiled_down_to_what_matters() {
        let log = "test\tRun checks\t2026-11-27T12:00:00.1234567Z Compiling foo v1\ntest\tRun checks\t2026-11-27T12:00:01.1234567Z error[E0425]: cannot find value `x`\ntest\tRun checks\t2026-11-27T12:00:02.1234567Z ##[error]Process completed with exit code 101.";
        let k = key_lines(log, 12);
        assert!(k.iter().any(|l| l.starts_with("error[E0425]")), "{k:?}");
        assert!(!k.iter().any(|l| l.contains("Compiling")), "{k:?}");
        assert!(!k.iter().any(|l| l.contains("2026-11-27T")), "{k:?}");
        assert!(!k.iter().any(|l| l.contains("##[")), "{k:?}");
    }

    #[test]
    fn the_reason_before_a_check_scripts_verdict_is_kept() {
        let lines = [
            "==> Release self-test",
            "Running target/release/cachyplay --self-test --quick",
            "self-test: can't open the audio device: no such file",
            "",
            "Check failed: the release build fails its quick self-test",
        ];
        let keep = mark_important(&lines);
        assert!(keep[2], "the reason is kept: {keep:?}");
        assert!(keep[4]);
    }

    #[test]
    fn failing_test_survives_long_build_output() {
        // Like `cargo test`: test results on stdout, then 60 build lines on stderr.
        let mut t = String::from("running 3 tests\n");
        for i in 0..50 {
            t.push_str(&format!("test filler_{i} ... ok\n"));
        }
        t.push_str("test pipeline::tests::demo ... FAILED\n\nfailures:\n\n");
        t.push_str("---- pipeline::tests::demo stdout ----\n");
        t.push_str("thread 'pipeline::tests::demo' panicked at src/pipeline.rs:9:5:\n");
        t.push_str("test result: FAILED. 2 passed; 1 failed\n");
        for i in 0..60 {
            t.push_str(&format!("   Compiling crate{i} v1.0.0\n"));
        }
        t.push_str("error: test failed, to rerun pass `--bin stowlock`\n");
        let out = shorten(&t).join("\n");
        assert!(out.contains("---- pipeline::tests::demo stdout ----"));
        assert!(out.contains("panicked at src/pipeline.rs:9:5"));
        assert!(out.contains("test result: FAILED"));
        assert!(out.contains("60 build progress lines hidden"));
        assert!(!out.contains("Compiling crate"));
    }

    #[test]
    fn redacts_at_write_time() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("stowlock.log");
        let l = Logger::new(Some(f.clone()));
        let tok = format!("ghp_{}", "a".repeat(36));
        l.info("push", &format!("token is {tok}"));
        let file = std::fs::read_to_string(&f).unwrap();
        assert!(!file.contains(&tok));
        assert!(file.contains("<secret>"));
        assert!(!l.text().contains(&tok));
    }

    #[test]
    fn records_steps() {
        let l = Logger::new(None);
        l.begin_run("Stage demo");
        l.step("Stage", StepStatus::Running, 0, "");
        l.step("Stage", StepStatus::Passed, 12, "ok");
        assert_eq!(l.steps().len(), 1);
        assert_eq!(l.steps()[0].status, StepStatus::Passed);
        for i in 0..4 {
            l.begin_run(&format!("run {i}"));
            l.step("Stage", StepStatus::Passed, 1, "");
        }
        let runs = l.runs();
        assert_eq!(runs.len(), 3, "last 3 runs of a project kept");
        assert_eq!(runs[2].label, "run 3");
        // A run that never got a step is reused, not left empty.
        l.begin_run("Stage x");
        l.begin_run("Push x");
        let runs = l.runs();
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[2].label, "Push x");
        assert_eq!(runs[1].label, "run 3");
    }

    #[test]
    fn each_project_keeps_its_own_runs() {
        // Five zips loaded at once: each starts a run before any has a step.
        let l = Logger::new(None);
        let names = ["one", "two", "three", "four", "five"];
        for n in names {
            l.for_project(n).begin_run(&format!("Stage {n}"));
        }
        for n in names.iter().rev() {
            let p = l.for_project(n);
            p.set_run_label(&format!("Push {n} v1"));
            p.step("Commit & push", StepStatus::Passed, 5, n);
        }
        let runs = l.runs();
        assert_eq!(runs.len(), 5, "one run each");
        for n in names {
            let mine = l.runs_for(Some(n));
            assert_eq!(mine.len(), 1, "{n}");
            assert_eq!(mine[0].label, format!("Push {n} v1"));
            assert_eq!(mine[0].steps[0].detail, n);
            assert_eq!(l.for_project(n).steps()[0].detail, n);
        }
        // A project with no run yet gets its own, not another's.
        l.for_project("six")
            .step("Stage", StepStatus::Passed, 1, "six");
        assert_eq!(l.runs_for(Some("six"))[0].steps[0].detail, "six");
        assert_eq!(l.runs_for(Some("five"))[0].steps.len(), 1);
        // Three per project, so a busy project can't push another's out.
        for i in 0..5 {
            let p = l.for_project("busy");
            p.begin_run(&format!("busy {i}"));
            p.step("Stage", StepStatus::Passed, 1, "");
        }
        assert_eq!(l.runs_for(Some("busy")).len(), 3);
        assert_eq!(l.runs_for(Some("one")).len(), 1);
    }

    #[test]
    fn long_build_output_is_shortened() {
        let mut text = String::new();
        for i in 0..400 {
            text.push_str(&format!("   Compiling crate{i} v1.0.0\n"));
        }
        for i in 0..100 {
            text.push_str(&format!("line {i}\n"));
            if i == 50 {
                text.push_str("test result: ok. 54 passed; 0 failed\n");
            }
        }
        let s = shorten(&text);
        assert!(s.len() < 70, "{}", s.len());
        assert!(s[0].contains("400 build progress lines hidden"));
        assert!(
            s.iter().any(|l| l.contains("test result: ok. 54 passed")),
            "results kept"
        );
        assert_eq!(shorten("a\nb").len(), 2);
    }

    #[test]
    fn recent_copies_only_the_lines_asked_for() {
        let l = Logger::new(None);
        let v0 = l.version();
        for n in 0..10 {
            l.for_project(if n % 2 == 0 { "a" } else { "b" })
                .info("t", &format!("line {n}"));
        }
        assert!(l.version() > v0, "adding lines changes the version");
        let got = l.recent(3, |e| e.project == "a");
        let msgs: Vec<&str> = got.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(
            msgs,
            ["line 4", "line 6", "line 8"],
            "newest three, oldest first"
        );
        let before = l.version();
        l.clear();
        assert_ne!(l.version(), before, "clearing changes the version");
        assert!(l.recent(5, |_| true).is_empty());
    }

    #[test]
    fn gradles_reason_is_kept() {
        let log = "kotlin-gradle\tStowLock's checks\t2026-12-06T18:57:49.3393392Z   FAILURE: Build failed with an exception.
kotlin-gradle\tStowLock's checks\t2026-12-06T18:57:49.3393392Z
kotlin-gradle\tStowLock's checks\t2026-12-06T18:57:49.3393392Z   * What went wrong:
kotlin-gradle\tStowLock's checks\t2026-12-06T18:57:49.3393392Z   An exception occurred applying plugin request [id: 'org.jetbrains.kotlin.jvm', version: '2.0.21']
kotlin-gradle\tStowLock's checks\t2026-12-06T18:57:49.3393392Z   > Unable to load class 'org.gradle.api.plugins.Convention'
kotlin-gradle\tStowLock's checks\t2026-12-06T18:57:49.3393392Z
kotlin-gradle\tStowLock's checks\t2026-12-06T18:57:49.3393392Z   * Try:
kotlin-gradle\tStowLock's checks\t2026-12-06T18:57:49.3393392Z   > Run with --stacktrace option to get the stack trace.
kotlin-gradle\tStowLock's checks\t2026-12-06T18:57:49.3403425Z   BUILD FAILED in 18s";
        let k = key_lines(log, 12);
        assert!(k.iter().any(|l| l.contains("* What went wrong")), "{k:?}");
        assert!(
            k.iter().any(|l| l.contains("applying plugin request")),
            "{k:?}"
        );
        assert!(k.iter().any(|l| l.contains("Convention")), "{k:?}");
        assert!(!k.iter().any(|l| l.contains("--stacktrace")), "{k:?}");
    }
}
