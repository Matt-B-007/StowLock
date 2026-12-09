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

/// The workflow jobs that failed, from a result's step list ("Failed: [test] Tests").
pub fn failed_jobs(tail: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in tail.lines() {
        if let Some(rest) = l.strip_prefix("Failed: [") {
            if let Some(job) = rest.split(']').next() {
                if !out.iter().any(|j| j == job) {
                    out.push(job.to_string());
                }
            }
        }
    }
    out
}

/// Added to a test summary when the failures look specific to this computer.
pub const MACHINE_SPECIFIC: &str = "looks specific to this computer";
/// Added to a test summary when the failures look like a font difference.
pub const FONT_SPECIFIC: &str = "looks like a font difference";
/// Added when StowLock's sandbox, not the project, stopped a step.
pub const SANDBOX_BLOCKED: &str = "StowLock's sandbox stopped it";

/// A font GitHub's Ubuntu machine also has: DejaVu Sans, Serif and Mono
/// (fonts-dejavu-core), Liberation (fonts-liberation) and Noto Color Emoji
/// (fonts-noto-color-emoji).
fn github_runner_font(name: &str) -> bool {
    let ttf = name.ends_with(".ttf");
    (ttf && name.starts_with("DejaVu") && !name.contains("Math"))
        || (ttf && name.starts_with("Liberation"))
        || name.starts_with("NotoColorEmoji")
}

/// The fonts on this computer that GitHub's Ubuntu machine has too.
fn dejavu_fonts(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(d) = dirs.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(github_runner_font)
            {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Are the DejaVu fonts installed (for the tools list)?
pub fn has_dejavu(root: &Path) -> bool {
    dejavu_fonts(root).iter().any(|f| {
        f.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("DejaVu"))
    })
}

/// A fontconfig file that offers only DejaVu, like GitHub's machine. Fonts a
/// project bundles still work when the app loads them itself (as it must on
/// GitHub too). None when DejaVu isn't installed (pacman: ttf-dejavu).
fn github_fonts_conf(dir: &Path, env: &TestEnv, system_fonts: &Path) -> Option<PathBuf> {
    if !has_dejavu(system_fonts) {
        return None;
    }
    let fonts = dejavu_fonts(system_fonts);
    let base = match &env.build_cache {
        Some(c) => c.join("stowlock-fonts"),
        None => python_env_dir(dir, env, "fonts").with_extension("fonts"),
    };
    let only = base.join("dejavu");
    let _ = std::fs::remove_dir_all(&only);
    std::fs::create_dir_all(&only).ok()?;
    for f in &fonts {
        let _ = std::os::unix::fs::symlink(f, only.join(f.file_name()?));
    }
    let conf = base.join("fonts.conf");
    let text = format!(
        // Any family it doesn't have falls back to DejaVu Sans, as on Ubuntu.
        "<?xml version=\"1.0\"?>\n<!DOCTYPE fontconfig SYSTEM \"fonts.dtd\">\n<fontconfig>\n  <dir>{}</dir>\n  <cachedir>{}</cachedir>\n  <match target=\"pattern\"><edit name=\"family\" mode=\"append_last\"><string>sans-serif</string></edit></match>\n  <alias><family>sans-serif</family><prefer><family>DejaVu Sans</family></prefer></alias>\n  <alias><family>serif</family><prefer><family>DejaVu Serif</family></prefer></alias>\n  <alias><family>monospace</family><prefer><family>DejaVu Sans Mono</family></prefer></alias>\n</fontconfig>\n",
        only.display(),
        base.join("cache").display()
    );
    std::fs::write(&conf, text).ok()?;
    Some(conf)
}

/// Does the failure look like text or layout that depends on the font?
fn font_related(output: &str) -> bool {
    let re = crate::re!(
        r"(?i)(text cut off|\bcut off\b|doesn't fit|does not fit|not enough (room|space)|\bglyph|\belided\b|font (not found|missing|fallback))"
    );
    // Only what went wrong counts: a passing test's name ("every_glyph_is_in
    // _the_fonts ... ok") says nothing about the failure.
    output.lines().any(|l| {
        let t = l.trim();
        let passed = t.ends_with("... ok")
            || t.ends_with(" PASSED")
            || t.starts_with("PASSED")
            || t.starts_with("ok ")
            || t.starts_with('\u{2713}');
        !passed && re.is_match(t)
    })
}

/// The names of failed tests (cargo, pytest, go, jest), shortest form,
/// in the order they appear, without repeats.
pub fn failed_tests(transcript: &str) -> Vec<String> {
    let pats = [
        crate::re!(r"(?m)^test (\S+) \.\.\. FAILED"),
        crate::re!(r"(?m)^FAILED (\S+)"),
        crate::re!(r"(?m)^\s*--- FAIL: (\S+)"),
        crate::re!(r"(?m)^\s*[✕×] (.+?)(?: \(\d+ ?m?s\))?$"),
    ];
    let mut out: Vec<String> = Vec::new();
    for re in &pats {
        for c in re.captures_iter(transcript) {
            let full = c[1].trim();
            // pipeline::tests::demo -> demo; tests/test_x.py::test_y -> test_y
            let short = full.rsplit("::").next().unwrap_or(full).to_string();
            if !out.contains(&short) {
                out.push(short);
            }
        }
    }
    out
}

/// "65 passed, 2 failed" plus the failed tests' names (up to 5).
pub fn with_failed_names(counts: String, transcript: &str) -> String {
    let names = failed_tests(transcript);
    if names.is_empty() {
        return counts;
    }
    let shown: Vec<&str> = names.iter().take(5).map(|s| s.as_str()).collect();
    let more = names.len().saturating_sub(5);
    let tail = if more > 0 {
        format!(" (+{more} more)")
    } else {
        String::new()
    };
    format!("{counts}: {}{tail}", shown.join(", "))
}

/// Pull the pass/fail counts out of test output (cargo, pytest, go, jest).
pub fn result_summary(transcript: &str) -> Option<String> {
    let plain = crate::util::strip_ansi(transcript);
    let transcript = plain.as_str();
    let cargo = crate::re!(r"test result: \w+\. (\d+) passed; (\d+) failed");
    let results: Vec<(u64, u64)> = cargo
        .captures_iter(transcript)
        .map(|c| {
            (
                c[1].parse::<u64>().unwrap_or(0),
                c[2].parse::<u64>().unwrap_or(0),
            )
        })
        .collect();
    if !results.is_empty() {
        // A check script that runs the same suite more than once (say, in
        // debug and then release) repeats the same results: count the
        // tests once and say how many times they ran.
        let times = (2..=results.len())
            .rev()
            .find(|&k| {
                results.len().is_multiple_of(k) && {
                    let n = results.len() / k;
                    results.chunks(n).all(|c| c == &results[..n])
                }
            })
            .filter(|_| results.iter().any(|r| r.0 + r.1 > 0))
            .unwrap_or(1);
        let once = &results[..results.len() / times];
        let p: u64 = once.iter().map(|r| r.0).sum();
        let f: u64 = once.iter().map(|r| r.1).sum();
        let tests = if p + f == 1 { "test" } else { "tests" };
        let ran = match times {
            1 => String::new(),
            2 => " (run twice)".into(),
            k => format!(" (run {k} times)"),
        };
        return Some(if f == 0 {
            format!("{p} {tests} passed{ran}")
        } else {
            format!("{p} passed, {f} failed{ran}")
        });
    }
    if let Some(t) = more_totals(transcript) {
        return Some(t);
    }
    let jest = transcript
        .lines()
        .find(|l| l.trim_start().starts_with("Tests:"));
    if let Some(l) = jest {
        return Some(l.trim().trim_start_matches("Tests:").trim().to_string());
    }
    if let Some(t) = pytest_totals(transcript) {
        return Some(t);
    }
    let ok = transcript
        .lines()
        .filter(|l| l.starts_with("ok ") || l.starts_with("ok\t"))
        .count();
    let fail = transcript
        .lines()
        .filter(|l| l.starts_with("FAIL\t") || l.starts_with("--- FAIL"))
        .count();
    if ok + fail > 0 {
        return Some(format!("{ok} package(s) passed, {fail} failed"));
    }
    None
}

/// "12 tests passed, 1 skipped" or "11 passed, 1 failed, 1 skipped".
fn counts_line(p: u64, f: u64, skipped: u64) -> String {
    let mut out = if f == 0 {
        format!("{p} test{} passed", if p == 1 { "" } else { "s" })
    } else {
        format!("{p} passed, {f} failed")
    };
    if skipped > 0 {
        out.push_str(&format!(", {skipped} skipped"));
    }
    out
}

/// Test counts from the other languages' test runners: Maven/Surefire,
/// CTest, dotnet test, RSpec, Minitest, PHPUnit, XCTest and Swift Testing,
/// dart/flutter test, ExUnit (mix test), deno test and bun test. Runs that
/// print one summary each (several modules or projects) are added up.
fn more_totals(t: &str) -> Option<String> {
    let num = |c: &regex::Captures, i: usize| -> u64 {
        c.get(i).and_then(|m| m.as_str().parse().ok()).unwrap_or(0)
    };
    // Sum every match of `re` with `f` turning it into (passed, failed, skipped).
    let sum = |re: &regex::Regex, f: &dyn Fn(&regex::Captures) -> (u64, u64, u64)| {
        let mut found = false;
        let (mut p, mut fl, mut sk) = (0, 0, 0);
        for c in re.captures_iter(t) {
            found = true;
            let (a, b, c) = f(&c);
            p += a;
            fl += b;
            sk += c;
        }
        found.then(|| counts_line(p, fl, sk))
    };
    // The last match only (runners that repeat their summary per suite).
    let last = |re: &regex::Regex, f: &dyn Fn(&regex::Captures) -> (u64, u64, u64)| {
        re.captures_iter(t).last().map(|c| {
            let (a, b, s) = f(&c);
            counts_line(a, b, s)
        })
    };
    // Maven: "Tests run: 5, Failures: 0, Errors: 0, Skipped: 0" (the summary
    // lines, not each class's, which add ", Time elapsed").
    let maven =
        crate::re!(r"(?m)Tests run: (\d+), Failures: (\d+), Errors: (\d+), Skipped: (\d+)\s*$");
    if let Some(r) = sum(maven, &|c| {
        let (run, f, e, s) = (num(c, 1), num(c, 2), num(c, 3), num(c, 4));
        (run.saturating_sub(f + e + s), f + e, s)
    }) {
        return Some(r);
    }
    let ctest = crate::re!(r"\d+% tests passed, (\d+) tests? failed out of (\d+)");
    if let Some(r) = sum(ctest, &|c| {
        (num(c, 2).saturating_sub(num(c, 1)), num(c, 1), 0)
    }) {
        return Some(r);
    }
    let dotnet =
        crate::re!(r"(?:Passed|Failed)!\s+-\s+Failed:\s+(\d+), Passed:\s+(\d+), Skipped:\s+(\d+)");
    if let Some(r) = sum(dotnet, &|c| (num(c, 2), num(c, 1), num(c, 3))) {
        return Some(r);
    }
    let dotnet9 =
        crate::re!(r"Test summary: total: \d+, failed: (\d+), succeeded: (\d+), skipped: (\d+)");
    if let Some(r) = sum(dotnet9, &|c| (num(c, 2), num(c, 1), num(c, 3))) {
        return Some(r);
    }
    let rspec = crate::re!(r"(\d+) examples?, (\d+) failures?(?:, (\d+) pending)?");
    if let Some(r) = sum(rspec, &|c| {
        let (e, f, p) = (num(c, 1), num(c, 2), num(c, 3));
        (e.saturating_sub(f + p), f, p)
    }) {
        return Some(r);
    }
    let minitest =
        crate::re!(r"(\d+) runs, \d+ assertions, (\d+) failures, (\d+) errors, (\d+) skips");
    if let Some(r) = sum(minitest, &|c| {
        let (n, f, e, s) = (num(c, 1), num(c, 2), num(c, 3), num(c, 4));
        (n.saturating_sub(f + e + s), f + e, s)
    }) {
        return Some(r);
    }
    let phpunit_ok = crate::re!(r"OK \((\d+) tests?, \d+ assertions?\)");
    if let Some(r) = sum(phpunit_ok, &|c| (num(c, 1), 0, 0)) {
        return Some(r);
    }
    let phpunit = crate::re!(r"(?m)^Tests: (\d+), Assertions: \d+(.*)$");
    if let Some(r) = sum(phpunit, &|c| {
        let rest = c.get(2).map(|m| m.as_str()).unwrap_or("");
        let field = |name: &str| -> u64 {
            regex::Regex::new(&format!(r"{name}: (\d+)"))
                .ok()
                .and_then(|r| r.captures(rest).and_then(|c| c[1].parse().ok()))
                .unwrap_or(0)
        };
        let (n, f, e, s) = (
            num(c, 1),
            field("Failures"),
            field("Errors"),
            field("Skipped"),
        );
        (n.saturating_sub(f + e + s), f + e, s)
    }) {
        return Some(r);
    }
    let xctest = crate::re!(r"Executed (\d+) tests?, with (\d+) failures?");
    if let Some(r) = last(xctest, &|c| {
        (num(c, 1).saturating_sub(num(c, 2)), num(c, 2), 0)
    }) {
        return Some(r);
    }
    let swift_testing = crate::re!(
        r"Test run with (\d+) tests?(?: in \d+ suites?)? (passed|failed)(?:.*?with (\d+) issues?)?"
    );
    if let Some(r) = last(swift_testing, &|c| {
        let n = num(c, 1);
        if &c[2] == "passed" {
            (n, 0, 0)
        } else {
            let f = num(c, 3).clamp(1, n.max(1));
            (n.saturating_sub(f), f, 0)
        }
    }) {
        return Some(r);
    }
    let dart =
        crate::re!(r"\+(\d+)(?: ~(\d+))?(?: -(\d+))?: (?:All tests passed|Some tests failed)");
    if let Some(r) = last(dart, &|c| (num(c, 1), num(c, 3), num(c, 2))) {
        return Some(r);
    }
    let exunit = crate::re!(
        r"(?m)^(?:(\d+) doctests?, )?(\d+) tests?, (\d+) failures?(?:, (\d+) skipped)?(?:, (\d+) excluded)?"
    );
    if let Some(r) = sum(exunit, &|c| {
        let (d, n, f, s) = (num(c, 1), num(c, 2), num(c, 3), num(c, 4));
        ((d + n).saturating_sub(f + s), f, s)
    }) {
        return Some(r);
    }
    // meson test: "Ok: 3", "Expected Fail: 0", "Fail: 1", "Skipped: 0".
    let meson_ok = crate::re!(r"(?m)^Ok:\s+(\d+)\s*$");
    if let Some(ok) = meson_ok.captures_iter(t).last() {
        let field = |name: &str| {
            regex::Regex::new(&format!(r"(?m)^{name}:\s+(\d+)\s*$"))
                .ok()
                .and_then(|r| r.captures_iter(t).last().map(|c| num(&c, 1)))
                .unwrap_or(0)
        };
        return Some(counts_line(
            num(&ok, 1) + field("Expected Fail"),
            field("Fail") + field("Unexpected Pass"),
            field("Skipped"),
        ));
    }
    let deno = crate::re!(
        r"(?:ok|FAILED) \| (\d+) passed(?: \(\d+ steps?\))? \| (\d+) failed(?: (?:\(\d+ steps?\) )?\| (\d+) ignored)?"
    );
    if let Some(r) = sum(deno, &|c| (num(c, 1), num(c, 2), num(c, 3))) {
        return Some(r);
    }
    let bun_pass = crate::re!(r"(?m)^\s*(\d+) pass\s*$");
    let bun_fail = crate::re!(r"(?m)^\s*(\d+) fail\s*$");
    let bun_skip = crate::re!(r"(?m)^\s*(\d+) skip\s*$");
    if let Some(p) = bun_pass.captures_iter(t).last() {
        let f = bun_fail
            .captures_iter(t)
            .last()
            .map(|c| num(&c, 1))
            .unwrap_or(0);
        let s = bun_skip
            .captures_iter(t)
            .last()
            .map(|c| num(&c, 1))
            .unwrap_or(0);
        return Some(counts_line(num(&p, 1), f, s));
    }
    None
}

/// Every pytest result in the output added up: a job often runs pytest
/// more than once (say, with and without an optional engine, then a small
/// extra suite), and the last result alone undercounts. Reads both the
/// "=== 5 passed in 1.2s ===" line and pytest -q's bare
/// "5 failed, 1154 passed, 6 skipped in 116.08s".
fn pytest_totals(transcript: &str) -> Option<String> {
    let banner =
        crate::re!(r"^=+ (.*(?:passed|failed|error).*?) (?:in [\d.]+s(?: \([\d:]+\))? )?=+$");
    let quiet = crate::re!(r"^(\d+ (?:failed|passed|errors?)\b.*?) in [\d.]+s");
    let part =
        crate::re!(r"(\d+) (passed|failed|skipped|errors?|xfailed|xpassed|deselected|warnings?)");
    // pytest's own order: failures first.
    let words = [
        "failed",
        "passed",
        "skipped",
        "error",
        "xfailed",
        "xpassed",
        "deselected",
    ];
    let mut totals = [0u64; 7];
    let mut found = false;
    for line in transcript.lines() {
        let line = line.trim();
        let Some(c) = banner.captures(line).or_else(|| quiet.captures(line)) else {
            continue;
        };
        found = true;
        for p in part.captures_iter(&c[1]) {
            let w = if &p[2] == "errors" { "error" } else { &p[2] };
            if let Some(i) = words.iter().position(|x| *x == w) {
                totals[i] += p[1].parse::<u64>().unwrap_or(0);
            }
        }
    }
    if !found {
        return None;
    }
    let parts: Vec<String> = words
        .iter()
        .zip(totals)
        .filter(|(_, n)| *n > 0)
        .map(|(w, n)| {
            let w = if *w == "error" && n != 1 { "errors" } else { w };
            format!("{n} {w}")
        })
        .collect();
    Some(if parts.is_empty() {
        "no tests ran".to_string()
    } else {
        parts.join(", ")
    })
}

fn run_step(dir: &Path, program: &str, args: &[&str], env: &TestEnv) -> Output {
    run_step_with(dir, program, args, env, &[])
}

fn run_step_with(
    dir: &Path,
    program: &str,
    args: &[&str],
    env: &TestEnv,
    extra: &[(String, String)],
) -> Output {
    run_step_labelled(dir, program, args, env, extra, &[], None, env.timeout_secs)
}

#[allow(clippy::too_many_arguments)]
fn run_step_labelled(
    dir: &Path,
    program: &str,
    args: &[&str],
    env: &TestEnv,
    extra: &[(String, String)],
    remove: &[String],
    label: Option<&str>,
    timeout_secs: u64,
) -> Output {
    if let Some(l) = label {
        crate::proc::set_live_label(l);
    }
    // In the sandbox, the program runs inside bubblewrap.
    let asked = (
        program.to_string(),
        args.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
    );
    let wrapped = sandbox_for(env, extra).map(|mut sb| {
        // The build cache appears as ./target (see TargetLink).
        if let Some(c) = &env.build_cache {
            let t = dir.join("target");
            let empty = std::fs::read_dir(&t).is_ok_and(|mut d| d.next().is_none());
            if t.is_dir() && !t.is_symlink() && empty {
                sb.binds.push((c.clone(), t));
            }
        }
        sb.wrap(dir, program, args)
    });
    let (program, args): (&str, Vec<&str>) = match &wrapped {
        Some(w) => ("bwrap", w.iter().map(String::as_str).collect()),
        None => (program, args.to_vec()),
    };
    let args = &args[..];
    let opts = Opts {
        cwd: Some(dir.to_path_buf()),
        timeout: Some(Duration::from_secs(timeout_secs)),
        cancel: Some(env.cancel.clone()),
        scrub_env: !env.pass_env,
        env: {
            let mut e = vec![("CI".into(), "true".into())];
            if let Some(c) = &env.build_cache {
                e.push(("CARGO_TARGET_DIR".into(), c.display().to_string()));
            }
            e.extend(extra.iter().cloned());
            e
        },
        stdin: None,
        env_remove: remove.to_vec(),
        live: true,
    };
    let mut o = proc::run(program, args, &opts);
    // Show the command that was asked for, not the sandbox around it.
    if wrapped.is_some() {
        o.program = asked.0;
        o.args = asked.1;
    }
    match label {
        Some(l) => env.log.command_as("tests", l, &o),
        None => env.log.command("tests", &o),
    }
    o
}

/// What in ~/.cargo a check may never change: its programs and settings.
const CARGO_LOCKED: [&str; 6] = ["bin", "env", "env.fish", "env.nu", "config", "config.toml"];

/// cargo's settings files that didn't exist before the checks are removed
/// after them: a check mustn't leave settings behind (a `rustc-wrapper`
/// would run with every later build).
struct CargoSettingsGuard(Vec<PathBuf>);

impl CargoSettingsGuard {
    fn new(env: &TestEnv) -> Option<Self> {
        if !sandboxed(env) {
            return None;
        }
        let cargo_home = std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| crate::util::home_dir().join(".cargo"));
        let missing = ["config", "config.toml"]
            .iter()
            .map(|f| cargo_home.join(f))
            .filter(|p| !p.exists())
            .collect();
        Some(Self(missing))
    }
}

impl Drop for CargoSettingsGuard {
    fn drop(&mut self) {
        for p in &self.0 {
            if p.is_file() {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// Will steps run in the sandbox?
fn sandboxed(env: &TestEnv) -> bool {
    env.sandbox && env.clean_home && env.build_cache.is_some() && crate::sandbox::available()
}

/// Variables that point tools at certificates: the only files in your home
/// folder the sandbox shows because the environment names them.
const CERT_VARS: [&str; 9] = [
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "CURL_CA_BUNDLE",
    "REQUESTS_CA_BUNDLE",
    "NODE_EXTRA_CA_CERTS",
    "GIT_SSL_CAINFO",
    "CARGO_HTTP_CAINFO",
    "PIP_CERT",
    "AWS_CA_BUNDLE",
];

/// The sandbox for a step, when sandboxed checks are on and possible: the
/// project and caches writable, the tools on the PATH readable, the rest of
/// the home folder hidden.
fn sandbox_for(env: &TestEnv, extra: &[(String, String)]) -> Option<crate::sandbox::Sandbox> {
    if !sandboxed(env) {
        return None;
    }
    let cache = env.build_cache.as_ref()?;
    let home = crate::util::home_dir();
    let var = |name: &str, default: PathBuf| {
        extra
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| PathBuf::from(v))
            .or_else(|| std::env::var_os(name).map(PathBuf::from))
            .unwrap_or(default)
    };
    let cargo_home = var("CARGO_HOME", home.join(".cargo"));
    let rustup_home = var("RUSTUP_HOME", home.join(".rustup"));
    let gopath = var("GOPATH", home.join("go"));
    let tmp = cache.join("stowlock-tmp");
    std::fs::create_dir_all(&tmp).ok()?;
    // ~/.cargo can be written (download caches, cargo audit's and cargo
    // deny's advisory databases and their lock files), but the programs in
    // ~/.cargo/bin and cargo's settings stay read-only, so a check can't swap
    // a program you run later. Rustup's toolchains are read-only too.
    let mut writable = vec![
        cache.clone(),
        cache
            .parent()
            .map(|p| p.join("stowlock-tools"))
            .unwrap_or_else(|| cache.join("stowlock-tools")),
        cargo_home.clone(),
        var("PIP_CACHE_DIR", home.join(".cache/pip")),
        var("npm_config_cache", home.join(".npm/_cacache")),
        gopath.join("pkg"),
        var("GOCACHE", home.join(".cache/go-build")),
    ];
    if let Some((_, h)) = extra.iter().find(|(k, _)| k == "HOME") {
        writable.push(PathBuf::from(h));
    }
    // A language's own tools folder in the home folder (Flutter keeps its
    // caches inside its SDK): writable, as the tool needs.
    for (k, v) in extra {
        if k == SANDBOX_WRITE {
            writable.extend(
                v.split(':')
                    .map(PathBuf::from)
                    .filter(|p| tool_folder_ok(p, &home)),
            );
        }
    }
    // Readable: Rust itself, tools on the PATH that live in the home folder
    // (~/.local/bin), and certificate files the environment points to.
    let mut readable: Vec<PathBuf> = vec![cargo_home.clone(), rustup_home];
    readable.extend(
        extra
            .iter()
            .filter(|(k, _)| k == "PATH")
            .flat_map(|(_, v)| v.split(':').map(PathBuf::from).collect::<Vec<_>>())
            .chain([home.join(".local/bin"), home.join(".local/lib")])
            .filter(|p| p.starts_with(&home)),
    );
    // Tools installed in the home folder (~/.bun, ~/.dotnet, an npm
    // folder): readable, so a check can run them.
    for (k, v) in extra {
        if k == SANDBOX_READ {
            readable.extend(
                v.split(':')
                    .map(PathBuf::from)
                    .filter(|p| tool_folder_ok(p, &home)),
            );
        }
    }
    for name in CERT_VARS {
        let value = extra
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
            .or_else(|| std::env::var(name).ok());
        if let Some(v) = value {
            let p = PathBuf::from(v);
            if p.is_absolute() && p.starts_with(&home) && p != home && p.exists() {
                readable.push(p);
            }
        }
    }
    readable.sort();
    readable.dedup();
    Some(crate::sandbox::Sandbox {
        home,
        writable,
        readable,
        locked: CARGO_LOCKED.iter().map(|f| cargo_home.join(f)).collect(),
        // A crates.io login stays private even though ~/.cargo is shared.
        hidden_files: vec![
            cargo_home.join("credentials.toml"),
            cargo_home.join("credentials"),
        ],
        binds: Vec::new(),
        tmp,
        offline: env.offline,
    })
}

/// The desktop session's variables: GitHub's machine has none, and apps read
/// them to decide how to look (effects, scaling, theme).
/// Language settings that would override LANG=C.UTF-8 (GitHub sets none).
const LOCALE_VARS: &[&str] = &[
    "LC_ALL",
    "LC_COLLATE",
    "LC_CTYPE",
    "LC_MESSAGES",
    "LC_NUMERIC",
    "LC_TIME",
    "LC_MONETARY",
    "LC_PAPER",
    "LC_NAME",
    "LC_ADDRESS",
    "LC_TELEPHONE",
    "LC_MEASUREMENT",
    "LC_IDENTIFICATION",
    "LANGUAGE",
];

const SESSION_VARS: &[&str] = &[
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_TYPE",
    "XDG_SESSION_DESKTOP",
    "XDG_SESSION_ID",
    "XDG_SESSION_CLASS",
    "XDG_SEAT",
    "XDG_VTNR",
    "DESKTOP_SESSION",
    "SESSION_MANAGER",
    "DBUS_SESSION_BUS_ADDRESS",
    "KDE_FULL_SESSION",
    "KDE_SESSION_VERSION",
    "KDE_SESSION_UID",
    "KDE_APPLICATIONS_AS_SCOPE",
    "GNOME_DESKTOP_SESSION_ID",
    "GNOME_SETUP_DISPLAY",
    "QT_QPA_PLATFORMTHEME",
    "QT_STYLE_OVERRIDE",
    "QT_AUTO_SCREEN_SCALE_FACTOR",
    "QT_SCREEN_SCALE_FACTORS",
    "QT_SCALE_FACTOR",
    "PLASMA_USE_QT_SCALING",
    "GTK_THEME",
    "GTK_MODULES",
    "GDK_SCALE",
    "GDK_BACKEND",
    "XCURSOR_THEME",
    "XCURSOR_SIZE",
    "SSH_AUTH_SOCK",
    "GPG_AGENT_INFO",
];

/// A fresh home folder for GitHub steps: (variables to set, variables to drop).
/// Tool caches (Rust, pip, npm, Go) still point at the real ones, so it stays fast.
/// Variables to set, and variables to leave out.
type EnvChanges = (Vec<(String, String)>, Vec<String>);

/// A short name for something long (8 hex digits).
fn short_id(s: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

/// A job's runtime folder with a short path: (where it is, the path the
/// job sees). In the sandbox, /tmp is the project's own sandbox folder, so
/// the job sees "/tmp/stowlock-run/<id>". Without it, it's
/// "/tmp/stowlock-run-<you>/<id>", in a folder only you can open.
fn runtime_dir(env: &TestEnv, job: &str) -> Option<(PathBuf, PathBuf)> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let cache = env.build_cache.as_ref();
    let id = short_id(&format!(
        "{}/{job}",
        cache.map(|c| c.display().to_string()).unwrap_or_default()
    ));
    if sandboxed(env) {
        let real = cache?.join("stowlock-tmp").join("stowlock-run").join(&id);
        return Some((real, PathBuf::from("/tmp/stowlock-run").join(id)));
    }
    let me = std::fs::metadata(crate::util::home_dir()).ok()?.uid();
    let base = std::env::temp_dir().join(format!("stowlock-run-{me}"));
    let _ = std::fs::create_dir(&base);
    // Only a folder that's ours and closed to everyone else.
    let m = std::fs::symlink_metadata(&base).ok()?;
    if !m.is_dir() || m.uid() != me {
        return None;
    }
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700)).ok()?;
    let real = base.join(id);
    Some((real.clone(), real))
}

fn clean_home(dir: &Path, env: &TestEnv, job: &str) -> Option<EnvChanges> {
    let real = std::env::var("HOME").ok().filter(|h| !h.is_empty())?;
    // Each job its own fresh home, like GitHub's separate machines.
    let home = match &env.build_cache {
        Some(c) => c.join("stowlock-home").join(job_folder(job)),
        None => python_env_dir(dir, env, job).with_extension("home"),
    };
    let _ = std::fs::remove_dir_all(&home);
    for d in [".config", ".local/share", ".local/state", ".cache"] {
        std::fs::create_dir_all(home.join(d)).ok()?;
    }
    // The runtime folder (where PipeWire, D-Bus and the like put their
    // sockets) has a short path, like GitHub's /run/user/1001: a socket's
    // path can't be longer than 108 bytes, and one under the build cache
    // could be ("pa_context_connect() failed: Connection refused").
    let (runtime, runtime_seen) = runtime_dir(env, job).unwrap_or_else(|| {
        let r = home.join(".run");
        (r.clone(), r)
    });
    let _ = std::fs::remove_dir_all(&runtime);
    std::fs::create_dir_all(&runtime).ok()?;
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700));
    }
    let runtime = runtime_seen;
    let h = |p: &str| home.join(p).display().to_string();
    let keep = |var: &str, default: String| std::env::var(var).unwrap_or(default);
    let set = vec![
        ("HOME".into(), home.display().to_string()),
        ("XDG_CONFIG_HOME".into(), h(".config")),
        ("XDG_DATA_HOME".into(), h(".local/share")),
        ("XDG_STATE_HOME".into(), h(".local/state")),
        ("XDG_CACHE_HOME".into(), h(".cache")),
        ("XDG_RUNTIME_DIR".into(), runtime.display().to_string()),
        (
            "CARGO_HOME".into(),
            keep("CARGO_HOME", format!("{real}/.cargo")),
        ),
        (
            "RUSTUP_HOME".into(),
            keep("RUSTUP_HOME", format!("{real}/.rustup")),
        ),
        (
            "PIP_CACHE_DIR".into(),
            keep("PIP_CACHE_DIR", format!("{real}/.cache/pip")),
        ),
        (
            "npm_config_cache".into(),
            keep("npm_config_cache", format!("{real}/.npm")),
        ),
        // GitHub's machines: plain C.UTF-8 and UTC. Your own language
        // settings sort and format differently ("engine.py" before
        // "__init__.py"; dates in your time zone), so tests that pass on
        // GitHub could fail here, or the other way round.
        ("LANG".into(), "C.UTF-8".into()),
        ("TZ".into(), "UTC".into()),
        ("GOPATH".into(), keep("GOPATH", format!("{real}/go"))),
        (
            "GOCACHE".into(),
            keep("GOCACHE", format!("{real}/.cache/go-build")),
        ),
    ];
    let unset = SESSION_VARS
        .iter()
        .chain(LOCALE_VARS)
        .map(|v| v.to_string())
        .collect();
    Some((set, unset))
}

/// The failures mention this computer itself (a running program, your real
/// home folder), not the project: they'd likely pass on GitHub.
/// Where cargo and rustup keep downloaded libraries and toolchains.
fn tool_homes() -> Vec<PathBuf> {
    let home = std::env::var("HOME").ok().filter(|h| h.len() > 1);
    let mut out = Vec::new();
    for (var, default) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
        if let Some(v) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            out.push(PathBuf::from(v));
        }
        if let Some(h) = &home {
            out.push(Path::new(h).join(default));
        }
    }
    out
}

fn machine_specific(output: &str, dir: &Path, env: &TestEnv) -> bool {
    let mut text = output.to_string();
    // The project's own folder and StowLock's cache are expected in paths.
    text = text.replace(&dir.display().to_string(), "<project>");
    if let Some(c) = &env.build_cache {
        text = text.replace(&c.display().to_string(), "<cache>");
    }
    // So are Rust's own folders: a panic inside a library names its source
    // under ~/.cargo/registry, which says nothing about this computer.
    for tool_home in tool_homes() {
        text = text.replace(&format!("{}/", tool_home.display()), "<tools>/");
    }
    let lower = text.to_ascii_lowercase();
    let running =
        crate::re!(r"(?i)(still running|already running|\(process \d+|\bpid \d+)").is_match(&text);
    let home = std::env::var("HOME")
        .ok()
        .filter(|h| h.len() > 1)
        .is_some_and(|h| lower.contains(&format!("{}/", h.to_ascii_lowercase())));
    running || home
}

/// Did any tests fail? ("1 failed, 1190 passed")
fn some_failed(text: &str) -> bool {
    crate::re!(r"(\d+) failed")
        .captures_iter(text)
        .any(|c| c[1].parse::<u64>().unwrap_or(0) > 0)
}

/// Did any tests pass? ("1154 passed", "75 passed, 0 failed")
fn some_passed(counts: &str) -> bool {
    crate::re!(r"(\d+) passed")
        .captures_iter(counts)
        .any(|c| c[1].parse::<u64>().unwrap_or(0) > 0)
}

/// Something really failed: failed tests, a panic, a compile error, a
/// formatting diff. Then a missing tool later on isn't the whole story.
fn real_failure(block: &str) -> bool {
    let failed = crate::re!(r"(\d+) failed")
        .captures_iter(block)
        .any(|c| c[1].parse::<u64>().unwrap_or(0) > 0);
    failed
        || [
            "panicked at",
            " FAILED",
            "AssertionError",
            "error[E",
            "Diff in ",
            "could not compile",
        ]
        .iter()
        .any(|w| block.contains(w))
}

/// The package names in a `sudo pacman -S --needed …` command.
pub fn pacman_packages(cmd: &str) -> Vec<String> {
    cmd.split_whitespace()
        .skip_while(|w| !w.starts_with("-S"))
        .skip(1)
        .filter(|w| !w.starts_with('-'))
        .filter(|w| {
            w.chars()
                .all(|c| c.is_ascii_alphanumeric() || "@._+-".contains(c))
        })
        .map(|w| w.to_string())
        .collect()
}

/// The `sudo pacman -S …` command a check script suggests, if any.
fn pacman_line(output: &str) -> Option<String> {
    output.lines().find_map(|l| {
        let i = l.find("sudo pacman -S")?;
        let cmd = l[i..].trim().trim_end_matches(['.', ')', '`']);
        Some(cmd.to_string())
    })
}

/// The tool a "not installed" message names, and the project's own advice
/// for installing it ("Install it with: …"), if it gives one.
/// A summary without its leading "Passed: " or "Skipped: ", for places
/// that already show the result next to it.
pub fn summary_detail(s: &str) -> &str {
    s.strip_prefix("Passed: ")
        .or_else(|| s.strip_prefix("Skipped: "))
        .or_else(|| s.strip_prefix("Can't run here: "))
        .unwrap_or(s)
}

/// Did the step stop because something isn't installed? Only a "not
/// installed" line among the last lines before it ended counts, and never a
/// heading: a project printing "== Tests (the Rust engine is not installed)"
/// at the start of its tests isn't saying it stopped for a missing tool.
fn stopped_for_missing_tool(output: &str) -> bool {
    let text = crate::util::strip_ansi(output);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let heading = |l: &str| {
        ["==", "##", "--", "**", ">>"]
            .iter()
            .any(|h| l.starts_with(h))
    };
    lines[lines.len().saturating_sub(15)..]
        .iter()
        .any(|l| !heading(l) && crate::logbook::is_missing_line(l))
}

fn named_missing_tool(output: &str) -> (Option<String>, Option<String>) {
    let mut tool = missing_command(output);
    let mut hint = None;
    if output.contains("could not choose a version") || output.contains("no default toolchain") {
        return (
            Some("a Rust version (rustup has none chosen yet)".into()),
            Some("rustup default stable".into()),
        );
    }
    // "shellcheck isn't installed", "shellcheck 0.11.0 is needed (found: none)"
    let phrase = crate::re!(
        r"(?i)([A-Za-z][\w.+-]*)(?: v?[\d.]+)? (?:isn't installed|is not installed|is needed)"
    );
    for l in output.lines() {
        let l = l.trim();
        let lower = l.to_ascii_lowercase();
        if tool.is_none() {
            if let Some(c) = phrase.captures(l) {
                let name = c[1].trim_matches('`');
                if !name.is_empty() && !name.eq_ignore_ascii_case("it") {
                    tool = Some(name.to_string());
                }
            }
            if let Some(i) = lower.find("no such command: ") {
                let name = l[i + 17..]
                    .trim()
                    .trim_matches(|c| c == '`' || c == '\'' || c == '"');
                if !name.is_empty() {
                    tool = Some(format!("cargo-{name}"));
                }
            }
        }
        if hint.is_none() {
            if let Some(i) = lower.find("install it with: ") {
                let h = l[i + 17..].trim().trim_end_matches('.');
                if !h.is_empty() {
                    hint = Some(h.to_string());
                }
            }
        }
    }
    (tool, hint)
}

/// The command a "command not found" line names.
fn missing_command(output: &str) -> Option<String> {
    output.lines().find_map(|l| {
        let l = l.trim();
        let rest = l.strip_suffix(": command not found")?;
        let name = rest.rsplit(": ").next()?.trim();
        (!name.is_empty() && !name.contains(' ')).then(|| name.to_string())
    })
}

/// How to get a missing tool on CachyOS / Arch.
fn install_hint(tool: &str) -> String {
    // Python and Node tools go into StowLock's own tools folder (one click,
    // no password, nothing system-wide); the rest come from pacman.
    if let Some(pkg) = crate::tools::python_tool(tool) {
        format!("pip install {pkg}")
    } else if let Some(pkg) = crate::tools::node_tool(tool) {
        format!("npm install -g {pkg}")
    } else {
        format!("sudo pacman -S {tool}")
    }
}

/// StowLock's shared folder for Cargo tools a workflow installs.
fn tools_dir(dir: &Path, env: &TestEnv) -> PathBuf {
    match env.build_cache.as_ref().and_then(|c| c.parent()) {
        Some(p) => p.join("stowlock-tools"),
        None => python_env_dir(dir, env, "tools").with_extension("tools"),
    }
}

/// StowLock's own Python environment for a project's pip installs.
/// A folder name for a job ("Tests (Ubuntu)" → "tests-ubuntu").
fn job_folder(job: &str) -> String {
    let mut out = String::new();
    for c in job.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "job".into()
    } else {
        out
    }
}

/// StowLock's own Python environment for one job's pip installs.
fn python_env_dir(dir: &Path, env: &TestEnv, job: &str) -> PathBuf {
    match &env.build_cache {
        Some(c) => c.join("stowlock-venv").join(job_folder(job)),
        None => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            dir.hash(&mut h);
            std::env::temp_dir().join(format!(
                "stowlock-venv-{:x}-{}",
                h.finish(),
                job_folder(job)
            ))
        }
    }
}

fn missing(tool: &str, pkg: &str) -> TestResult {
    TestResult::skipped(
        &format!("Skipped: {tool} not installed"),
        Some(&format!("sudo pacman -S {pkg}")),
    )
}

/// Run the checks for a stack. Steps stop at the first failure.
/// A GitHub step that failed here (the check goes on with the other jobs).
struct StepFailure {
    step: String,
    what: String,
    counts: String,
    note: String,
    block: String,
    hint: Option<String>,
}

/// Run the project's GitHub workflow steps here, as GitHub would.
/// Run a container job here with podman, as GitHub would: the project at
/// /github/workspace, the job's steps as one script. The image is downloaded
/// the first time (it can be large), with its progress shown live. Rootless
/// podman: files the job writes belong to you, not root.
fn run_in_container(
    dir: &Path,
    image: &str,
    script: &str,
    job_env: &[(String, String)],
    env: &TestEnv,
    label: &str,
) -> proc::Output {
    let opts = |secs: u64| {
        let mut o = proc::Opts::in_dir(dir).with_timeout(secs);
        o.cancel = Some(env.cancel.clone());
        o.live = true;
        o
    };
    let have = proc::run("podman", &["image", "exists", image], &opts(30));
    if !have.ok() {
        proc::set_live_label(&format!(
            "{label} · downloading the {image} image (first time only)"
        ));
        env.log.info(
            "tests",
            &format!("Downloading the {image} container image (first time only; it can take a few minutes)"),
        );
        let pull = proc::run("podman", &["pull", image], &opts(3600));
        env.log.command("tests", &pull);
        if !pull.ok() {
            return pull;
        }
    }
    proc::set_live_label(label);
    // The script lives beside the build cache, read-only inside.
    let scripts = env
        .build_cache
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("stowlock"))
        .join("stowlock-container");
    let _ = std::fs::create_dir_all(&scripts);
    let file = scripts.join("job.sh");
    if std::fs::write(&file, script).is_err() {
        return proc::run(
            "sh",
            &[
                "-c",
                "echo \"StowLock couldn't write the container job's script\" >&2; exit 1",
            ],
            &proc::Opts::default_timeout(),
        );
    }
    let ws = format!("{}:/github/workspace", dir.display());
    let sc = format!("{}:/stowlock:ro", scripts.display());
    let mut args: Vec<String> = vec![
        "run".into(),
        "--rm".into(),
        "--security-opt".into(),
        "label=disable".into(),
        "-v".into(),
        ws,
        "-v".into(),
        sc,
        "-w".into(),
        "/github/workspace".into(),
    ];
    // ./target points at the build cache: the same path inside.
    if let Some(c) = &env.build_cache {
        args.extend(["-v".into(), format!("{0}:{0}", c.display())]);
    }
    if env.offline {
        args.extend(["--network".into(), "none".into()]);
    }
    for (k, v) in [
        ("CI", "true"),
        ("GITHUB_ACTIONS", "true"),
        ("GITHUB_WORKSPACE", "/github/workspace"),
        ("HOME", "/github/home"),
    ] {
        args.extend(["-e".into(), format!("{k}={v}")]);
    }
    for (k, v) in job_env {
        args.extend(["-e".into(), format!("{k}={v}")]);
    }
    args.push(image.into());
    args.extend([
        "sh".into(),
        "-c".into(),
        "mkdir -p /github/home; if command -v bash >/dev/null 2>&1; then exec bash -e /stowlock/job.sh; else exec sh -e /stowlock/job.sh; fi".into(),
    ]);
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let o = proc::run("podman", &a, &opts(env.timeout_secs.max(3600)));
    env.log.command_as("tests", label, &o);
    o
}

fn run_plan(dir: &Path, plan: &crate::workflows::Plan, env: &TestEnv) -> TestResult {
    let start = Instant::now();
    // What the earlier steps did, one line each; the failing step in full.
    let mut done: Vec<String> = Vec::new();
    let mut transcript = String::new();
    let skipped_note = || -> String {
        if plan.skipped.is_empty() {
            return String::new();
        }
        let mut n = String::from("\nSkipped on this computer (GitHub only):\n");
        for sk in &plan.skipped {
            n.push_str(&format!("  - {}: {} ({})\n", sk.job, sk.name, sk.why));
        }
        n
    };
    let finish =
        |done: &[String], status: TestStatus, summary: String, last: &str, hint: Option<String>| {
            let mut tail = done.join("\n");
            if !last.is_empty() {
                if !tail.is_empty() {
                    tail.push('\n');
                }
                tail.push_str(&crate::logbook::shorten(last).join("\n"));
            }
            tail.push_str(&skipped_note());
            TestResult {
                status,
                summary,
                tail,
                duration: start.elapsed(),
                hint,
            }
        };
    let jobs = plan.github_only_jobs();
    let jobs_note = match jobs.len() {
        0 => String::new(),
        1 => format!(" · \"{}\" runs only on GitHub", jobs[0]),
        _ => format!(" · {} jobs run only on GitHub", jobs.len()),
    };
    let ran_of = |n: usize| format!("Ran {n} of {} GitHub steps here{jobs_note}", plan.total());
    let mut py_env: Vec<(String, String)> = Vec::new();
    // Steps that couldn't run here (something missing): (what it needs, how
    // to get it). The rest still run; GitHub runs these ones.
    let mut cant_run: Vec<(String, Option<String>)> = Vec::new();
    // Tools StowLock installed for checks: its Python environment and its
    // shared Cargo tools folder, searched before the system's.
    let tools_root = tools_dir(dir, env);
    // A project whose checks use actionlint: fetched into the tools folder
    // when it isn't installed, so those checks run here too.
    if crate::tools::project_uses_actionlint(dir)
        && proc::which("actionlint").is_none()
        && !tools_root.join("bin").join("actionlint").exists()
    {
        let _ = crate::tools::fetch_actionlint(&tools_root, env.log);
    }
    // The project's Python environment comes first (its packages), then the
    // system's own tools, and StowLock's tools folder only as a fallback, so a
    // copy StowLock built earlier never hides the version you installed.
    let mut tool_paths: Vec<PathBuf> = Vec::new();
    let mut ran = 0usize;
    // GitHub runs each job on its own clean machine, and a failing job doesn't
    // stop the others: here each job gets its own fresh home and Python
    // environment, and a failure only stops the rest of its own job.
    let mut current_job: Option<String> = None;
    let mut home_env: Vec<(String, String)> = Vec::new();
    let mut session_vars: Vec<String> = Vec::new();
    let mut failed_jobs: Vec<String> = Vec::new();
    let mut failures: Vec<StepFailure> = Vec::new();
    let mut fonts_missing = false;
    for (i, step) in plan.steps.iter().enumerate() {
        if !env.only_jobs.is_empty() && !env.only_jobs.contains(&step.job) {
            continue;
        }
        if current_job.as_deref() != Some(step.job.as_str()) {
            current_job = Some(step.job.clone());
            py_env.clear();
            tool_paths.clear();
            (home_env, session_vars) = if env.clean_home {
                clean_home(dir, env, &step.job).unwrap_or_default()
            } else {
                Default::default()
            };
            if env.github_fonts {
                match github_fonts_conf(dir, env, Path::new("/usr/share/fonts")) {
                    Some(conf) => {
                        home_env.push(("FONTCONFIG_FILE".into(), conf.display().to_string()));
                        session_vars.push("FONTCONFIG_PATH".into());
                    }
                    None => fonts_missing = true,
                }
            }
        }
        if failed_jobs.contains(&step.job) {
            done.push(format!(
                "Not run: [{}] {} (an earlier step in this job failed)",
                step.job, step.name
            ));
            continue;
        }
        let mut cmd = match &env.build_cache {
            Some(c) => crate::workflows::use_build_cache(&step.run, c),
            None => step.run.clone(),
        };
        let wd = match &step.workdir {
            Some(w) if !w.contains("..") => dir.join(w),
            _ => dir.to_path_buf(),
        };
        let label = format!("[{}] {}", step.job, step.name);
        let mut timeout = env.timeout_secs;
        if step.python_deps {
            // pip installs go into StowLock's own environment, never system-wide.
            if py_env.is_empty() {
                let venv = python_env_dir(dir, env, &step.job);
                // A fresh environment every check, as on GitHub, so nothing
                // built by an earlier check (an older version of the project)
                // can stand in. pip's download cache keeps this quick.
                let _ = std::fs::remove_dir_all(&venv);
                if !venv.join("bin").join("python").exists() {
                    let v = venv.display().to_string();
                    let o = run_step_with(dir, "python3", &["-m", "venv", &v], env, &[]);
                    if !o.ok() {
                        return finish(&done, TestStatus::Skipped,
                            format!(
                                "Can't run here: StowLock couldn't make a Python environment for \"{}\" · {}",
                                step.name,
                                ran_of(i)
                            ),
                            &format!("$ python3 -m venv\n{}", o.combined()),
                            Some("sudo pacman -S python".into()),
                        );
                    }
                }
                py_env = vec![
                    ("VIRTUAL_ENV".into(), venv.display().to_string()),
                    ("PIP_DISABLE_PIP_VERSION_CHECK".into(), "1".into()),
                ];
                tool_paths.insert(0, venv.join("bin"));
            }
            cmd = cmd.replace(" --user", "");
            timeout = timeout.max(900);
        }
        if step.cargo_tools {
            // Cargo tools go into StowLock's own tools folder (built once,
            // then reused by every project); tools you already have are kept.
            let _ = std::fs::create_dir_all(&tools_root);
            py_env.retain(|(k, _)| k != "CARGO_INSTALL_ROOT");
            py_env.push((
                "CARGO_INSTALL_ROOT".into(),
                tools_root.display().to_string(),
            ));
            timeout = timeout.max(1800);
        }
        let mut step_env = home_env.clone();
        step_env.extend(step.env.iter().cloned());
        step_env.extend(py_env.iter().cloned());
        let path = tool_paths
            .iter()
            .map(|p| p.display().to_string())
            .chain(std::iter::once(if env.clean_home {
                proc::checks_path()
            } else {
                proc::full_path()
            }))
            .chain(std::iter::once(
                tools_root.join("bin").display().to_string(),
            ))
            .collect::<Vec<_>>()
            .join(":");
        step_env.push(("PATH".into(), path));
        let o = match &step.container {
            Some(image) => run_in_container(dir, image, &step.run, &step.env, env, &label),
            None => run_step_labelled(
                &wd,
                "bash",
                &["-e", "-o", "pipefail", "-c", &cmd],
                env,
                &step_env,
                &session_vars,
                Some(&label),
                timeout,
            ),
        };
        // A container job names the step it stopped in.
        let label = match (&step.container, o.ok()) {
            (Some(_), false) => crate::workflows::container_step(&o.combined())
                .map(|s| format!("[{}] {s}", step.job))
                .unwrap_or(label),
            _ => label,
        };
        let out = crate::util::strip_ansi(&o.combined());
        let block = format!("$ {label}\n{out}\n");
        transcript.push_str(&block);
        if o.cancelled {
            return finish(
                &done,
                TestStatus::Cancelled,
                "Cancelled".into(),
                &block,
                None,
            );
        }
        if o.ok() {
            ran += 1;
            let counts = result_summary(&block)
                .map(|c| format!(" · {c}"))
                .unwrap_or_default();
            done.push(format!("Passed: {label}{counts}"));
            continue;
        }
        // Something this step needs isn't on this computer: it can't run here,
        // which isn't the same as the project's tests failing.
        let needs = plan
            .skipped
            .iter()
            .rev()
            .find(|sk| sk.job == step.job && sk.is_install() && sk.before <= i);
        let missing_evidence = stopped_for_missing_tool(&out);
        // House Standard: a check script exits 3 when only tools are missing.
        let tools_missing_exit =
            o.code == Some(3) && (step.run.contains("check.sh") || missing_evidence);
        if tools_missing_exit {
            let (tool, own_hint) = named_missing_tool(&out);
            let packages = pacman_line(&out)
                .map(|l| pacman_packages(&l))
                .unwrap_or_default();
            // The script's own list names tools, never the project's code:
            // keep all of it in the log (and so in bug reports).
            for l in out.lines().filter(|l| !l.trim().is_empty()).take(20) {
                env.log.warn("tests", &format!("  {}", l.trim()));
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
            done.push(format!(
                "Can't run here: {label} (needs {shown}; GitHub runs it)"
            ));
            // The script's own list of what's missing, in full: it names
            // tools, never the project's code.
            done.extend(
                out.lines()
                    .map(str::trim_end)
                    .filter(|l| !l.trim().is_empty())
                    .take(12)
                    .map(|l| format!("  {}", l.trim())),
            );
            let hint = pacman_line(&out)
                .or(own_hint)
                .or_else(|| tool.as_deref().map(install_hint));
            cant_run.push((shown, hint));
            continue;
        }
        if o.code == Some(127) {
            let tool = missing_command(&out).unwrap_or_else(|| "a command it uses".into());
            let shown = if tool.contains(' ') {
                tool.clone()
            } else {
                format!("`{tool}`")
            };
            done.push(format!(
                "Can't run here: {label} (needs {shown}; GitHub runs it)"
            ));
            let hint = (!tool.contains(' ')).then(|| install_hint(&tool));
            cant_run.push((shown, hint));
            continue;
        }
        // A project's own script that stops because a tool isn't installed
        // ("shellcheck isn't installed") can't run here either, as long as
        // nothing actually failed before it.
        if missing_evidence && needs.is_none() && !real_failure(&block) {
            let (tool, own_hint) = named_missing_tool(&out);
            let shown = tool
                .as_ref()
                .map(|t| format!("`{t}`"))
                .unwrap_or_else(|| "a tool it uses".into());
            let counts = result_summary(&block)
                .map(|c| format!(", after {c}"))
                .unwrap_or_default();
            done.push(format!(
                "Can't run here: {label} (needs {shown}{counts}; GitHub runs it)"
            ));
            let hint = own_hint.or_else(|| tool.as_deref().map(install_hint));
            cant_run.push((shown, hint));
            continue;
        }
        if let (Some(sk), true) = (needs, missing_evidence && !real_failure(&block)) {
            let what = match named_missing_tool(&out).0 {
                Some(t) => format!("`{t}`"),
                None => format!("what \"{}\" installs on GitHub", sk.name),
            };
            done.push(format!(
                "Can't run here: {label} (needs {what}; GitHub runs it)"
            ));
            done.extend(
                crate::logbook::shorten(&out)
                    .into_iter()
                    .filter(|l| crate::logbook::is_missing_line(l))
                    .take(3)
                    .map(|l| format!("  {}", l.trim())),
            );
            let hint = sk.run.as_ref().map(|r| {
                format!(
                    "GitHub installs it with: {}",
                    r.lines()
                        .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
                        .unwrap_or(r)
                        .trim()
                )
            });
            cant_run.push((what, hint));
            continue;
        }
        let what = if o.timed_out { "timed out" } else { "failed" };
        let counts = result_summary(&block)
            .map(|c| format!(" · {}", with_failed_names(c, &block)))
            .unwrap_or_default();
        let machine = machine_specific(&out, dir, env);
        // Only a failing test can be a font difference (a build or tool
        // problem never is), and only with font-shaped words in the output.
        let fonts = env.github_fonts
            && !fonts_missing
            && (!failed_tests(&block).is_empty() || some_failed(&block))
            && font_related(&block);
        // Only mention a skipped install when it could be the cause: tests
        // that ran (and mostly passed) clearly had what they needed.
        let ran_tests =
            result_summary(&block).is_some_and(|c| some_passed(&c)) || real_failure(&block);
        let blocked = env.sandbox && env.clean_home && crate::sandbox::blocked(&block);
        let hint = if blocked {
            Some("StowLock's sandbox stopped this step, not your project: it tried to write somewhere the sandbox keeps read-only. GitHub's machine allows it, so it will most likely pass there. Re-check without the sandbox to be sure, or push anyway.".to_string())
        } else if fonts {
            Some("This looks like a font difference. StowLock ran it with only the fonts GitHub's machine has (DejaVu, Liberation and emoji), so it would fail on GitHub too. The project should bundle its fonts and load them at startup, and let text that might not fit shorten with a tooltip. Copy for AI asks for that.".to_string())
        } else if machine {
            Some("These failures mention things on this computer that GitHub's machine doesn't have, such as a running copy of the app or your home folder. They'll likely pass on GitHub. Quit the running copy and Re-check, or push anyway.".to_string())
        } else {
            needs.filter(|_| !ran_tests).map(|sk| {
                format!(
                    "This step comes after \"{}\", which only runs on GitHub. If it needs what that step installs, it can't pass here.",
                    sk.name
                )
            })
        };
        let note = if blocked {
            format!(" · {SANDBOX_BLOCKED}")
        } else if fonts {
            format!(" · {FONT_SPECIFIC}")
        } else if machine {
            format!(" · {MACHINE_SPECIFIC}")
        } else {
            String::new()
        };
        ran += 1;
        done.push(format!("Failed: {label}"));
        failed_jobs.push(step.job.clone());
        failures.push(StepFailure {
            step: step.name.clone(),
            what: what.to_string(),
            counts,
            note,
            block,
            hint,
        });
    }
    // Each job's result, when there's more than one ("test failed, rust passed").
    let mut job_order: Vec<&str> = Vec::new();
    for st in &plan.steps {
        if !job_order.contains(&st.job.as_str()) {
            job_order.push(&st.job);
        }
    }
    let jobs_line = if job_order.len() > 1 {
        let each: Vec<String> = job_order
            .iter()
            .map(|j| {
                let cant = done
                    .iter()
                    .filter(|d| d.starts_with(&format!("Can't run here: [{j}]")))
                    .count();
                let state = if failed_jobs.iter().any(|f| f == j) {
                    "failed".to_string()
                } else if done
                    .iter()
                    .any(|d| d.starts_with(&format!("Passed: [{j}]")))
                {
                    // A step that couldn't run here never counts as passing.
                    match cant {
                        0 => "passed".to_string(),
                        1 => "passed, 1 step couldn't run here".to_string(),
                        n => format!("passed, {n} steps couldn't run here"),
                    }
                } else if !env.only_jobs.is_empty() && !env.only_jobs.iter().any(|o| o == j) {
                    "not re-checked".to_string()
                } else {
                    "couldn't run here".to_string()
                };
                format!("{j} {state}")
            })
            .collect();
        format!(" · jobs: {}", each.join(", "))
    } else {
        String::new()
    };
    let jobs_line = if fonts_missing {
        format!("{jobs_line} · fonts not limited to GitHub's (install ttf-dejavu)")
    } else {
        jobs_line
    };
    if let Some(first) = failures.first() {
        let blocks: Vec<String> = failures.iter().map(|f| f.block.clone()).collect();
        // Steps that couldn't run here are said even when another failed.
        let cant_note = match cant_run.len() {
            0 => String::new(),
            1 => " · 1 step couldn't run here".to_string(),
            n => format!(" · {n} steps couldn't run here"),
        };
        return finish(
            &done,
            TestStatus::Failed,
            format!(
                "GitHub step \"{}\" {} · {}{}{}{cant_note}{jobs_line}",
                first.step,
                first.what,
                ran_of(ran),
                first.counts,
                failures
                    .iter()
                    .map(|f| f.note.as_str())
                    .find(|n| !n.is_empty())
                    .unwrap_or("")
            ),
            &blocks.join("\n"),
            failures.iter().find_map(|f| f.hint.clone()),
        );
    }
    let counts = result_summary(&transcript)
        .map(|c| format!(" · {c}"))
        .unwrap_or_default();
    let step_skips = plan.skipped.iter().filter(|s| !s.whole_job).count();
    let skipped = if step_skips == 0 {
        String::new()
    } else {
        // Steps that only make sense on GitHub's machine (checkout, caches).
        format!(
            " · {step_skips} step{} only for GitHub's machine",
            if step_skips == 1 { "" } else { "s" }
        )
    };
    if cant_run.is_empty() {
        return finish(
            &done,
            TestStatus::Passed,
            format!("Passed: {}{skipped}{counts}{jobs_line}", ran_of(ran)),
            "",
            None,
        );
    }
    // Everything that could run here passed; a few steps need something this
    // computer doesn't have. That's a pass with a note, not a problem.
    let mut needs: Vec<&str> = cant_run.iter().map(|(w, _)| w.as_str()).collect();
    needs.dedup();
    let n = cant_run.len();
    // "1 step needs `actionlint`, which isn't installed here · GitHub runs it"
    let note = format!(
        "{n} step{} {} {}, which {} installed here · GitHub runs {}",
        if n == 1 { "" } else { "s" },
        if n == 1 { "needs" } else { "need" },
        needs.join(", "),
        if needs.len() == 1 { "isn't" } else { "aren't" },
        if n == 1 { "it" } else { "them" }
    );
    let hint = cant_run.iter().find_map(|(_, h)| h.clone());
    if ran == 0 {
        return finish(
            &done,
            TestStatus::Skipped,
            format!("Can't run here: {note}{counts}"),
            "",
            hint,
        );
    }
    finish(
        &done,
        TestStatus::Passed,
        format!("Passed: {}{counts} · {note}{jobs_line}", ran_of(ran)),
        "",
        hint,
    )
}

/// Exact mode: run the GitHub workflows with act, in containers like GitHub's.
fn run_with_act(dir: &Path, env: &TestEnv) -> Option<TestResult> {
    if proc::which("act").is_none() || proc::which("docker").is_none() {
        return None;
    }
    let start = Instant::now();
    let long = TestEnv {
        timeout_secs: env.timeout_secs.max(1800),
        cancel: env.cancel.clone(),
        pass_env: env.pass_env,
        log: env.log,
        build_cache: None,
        match_github: false,
        exact: false,
        clean_home: false,
        github_fonts: false,
        sandbox: false,
        offline: false,
        only_jobs: Vec::new(),
        containers: false,
    };
    let o = run_step(dir, "act", &["push", "--rm"], &long);
    let transcript = format!("$ act push --rm\n{}\n", o.combined());
    let status = if o.cancelled {
        TestStatus::Cancelled
    } else if o.ok() {
        TestStatus::Passed
    } else {
        TestStatus::Failed
    };
    let counts = result_summary(&transcript)
        .map(|c| format!(" · {c}"))
        .unwrap_or_default();
    Some(TestResult {
        status,
        summary: match status {
            TestStatus::Passed => {
                format!("Passed: your GitHub workflows, run exactly (act){counts}")
            }
            _ => format!("GitHub workflows (act) failed{counts}"),
        },
        tail: crate::logbook::shorten(&transcript).join("\n"),
        duration: start.elapsed(),
        hint: None,
    })
}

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
            let what = if o.timed_out { "timed out" } else { "failed" };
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

/// Extra folders a sandboxed step may read, or change (colon-separated),
/// passed with its environment.
const SANDBOX_READ: &str = "STOWLOCK_SANDBOX_READ";
const SANDBOX_WRITE: &str = "STOWLOCK_SANDBOX_WRITE";

/// A tool folder the sandbox may show: inside a home folder, and never a
/// home folder itself.
fn tool_folder_ok(p: &Path, home: &Path) -> bool {
    let in_home = p.starts_with(home) && p != home;
    let in_other = p
        .strip_prefix("/home")
        .map(|r| r.components().count() >= 2)
        .unwrap_or(false);
    in_home || in_other
}

/// The folder in the home folder that holds an installed program, for the
/// sandbox to show: ~/.bun for ~/.bun/bin/bun, ~/.npm-global for an npm
/// install (following the link to where it really is), ~/.local/share/x for
/// ~/.local/share/x/bin/y. None for programs outside the home folder, and
/// never the home folder itself or a private folder in it.
fn tool_root(program: &str, home: &Path) -> Option<PathBuf> {
    let path = proc::which(program)?;
    let real = std::fs::canonicalize(&path).unwrap_or(path);
    // The home folder it's in: yours, or (when StowLock runs as another
    // user, like root with sudo) the one under /home it was installed in.
    let base = if real.starts_with(home) {
        home.to_path_buf()
    } else {
        let mut c = real.strip_prefix("/home").ok()?.components();
        Path::new("/home").join(c.next()?)
    };
    let home = base.as_path();
    let rel = real.strip_prefix(home).ok()?;
    let mut parts = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string());
    let first = parts.next()?;
    if matches!(
        first.as_str(),
        ".ssh" | ".gnupg" | ".config" | ".password-store" | ".mozilla" | ".pki"
    ) {
        return None;
    }
    // ~/.local/bin is shown already; ~/.local/share/<tool> is its own root.
    if first == ".local" {
        let second = parts.next()?;
        if second == "share" || second == "lib" {
            let third = parts.next()?;
            return Some(home.join(".local").join(second).join(third));
        }
        return None;
    }
    // A loose program right in the home folder: just that file's folder.
    parts.next()?;
    Some(home.join(first))
}

/// The built-in checks for the languages in `langs`: run in a copy of the
/// project, with each tool's downloads cached between checks.
/// When a step failed because packages couldn't be downloaded (no internet,
/// or a package server refusing: "429 Too Many Requests", a 502), what to add
/// to the summary: it isn't the project's code, and trying later may pass.
pub fn download_trouble(transcript: &str) -> Option<&'static str> {
    let offline = crate::re!(
        r"Name or service not known|Could not resolve host|Temporary failure in name resolution|Network is unreachable|getaddrinfo (?:ENOTFOUND|EAI_AGAIN)"
    );
    let refused = crate::re!(
        r"(?i)status code:? (?:429|50[234])\b|\b429 Too Many Requests|Too Many Requests for url|HTTP (?:error )?(?:429|50[234])\b"
    );
    if offline.is_match(transcript) {
        Some(" (couldn't reach the internet to download packages)")
    } else if refused.is_match(transcript) {
        Some(" (a package server refused the download for now, too many requests or a server error: not your code; try again in a few minutes)")
    } else {
        None
    }
}

fn run_lang(dir: &Path, stack: Stack, env: &TestEnv) -> TestResult {
    let start = Instant::now();
    let holder = tempfile::tempdir();
    let base = match (&env.build_cache, &holder) {
        (Some(c), _) => c.join("lang"),
        (None, Ok(t)) => t.path().to_path_buf(),
        (None, Err(e)) => {
            return TestResult::skipped(
                &format!("Skipped: couldn't make a folder for the checks ({e})"),
                None,
            )
        }
    };
    let (work, build, pkg) = (base.join("work"), base.join("build"), base.join("pkg"));
    let made = std::fs::create_dir_all(&build)
        .and_then(|_| std::fs::create_dir_all(&pkg))
        .and_then(|_| crate::langs::copy_for_checks(dir, &work));
    if let Err(e) = made {
        return TestResult::skipped(
            &format!("Skipped: couldn't copy the project for the checks ({e})"),
            None,
        );
    }
    let plan = match crate::langs::plan(&work, stack, &build) {
        Ok(p) => p,
        Err(skip) => return TestResult::skipped(&skip.summary, skip.hint.as_deref()),
    };
    let mut extra = crate::langs::cache_env(&pkg);
    // The language's tools, where they're installed in the home folder.
    let home = crate::util::home_dir();
    let roots: Vec<String> = plan
        .steps
        .iter()
        .filter_map(|st| tool_root(&st.prog, &home))
        .map(|p| p.display().to_string())
        .collect();
    if !roots.is_empty() {
        let key = if stack == Stack::Flutter {
            SANDBOX_WRITE
        } else {
            SANDBOX_READ
        };
        extra.push((key.into(), roots.join(":")));
    }
    let mut transcript = String::new();
    let finish = |status: TestStatus, summary: String, transcript: &str| TestResult {
        status,
        summary,
        tail: crate::logbook::shorten(transcript).join("\n"),
        duration: start.elapsed(),
        hint: None,
    };
    let mut ran: Vec<String> = Vec::new();
    if plan.builtin_web {
        crate::proc::set_live_label(&format!("[{}] Check the links between pages", stack.name()));
        let (ok, out) = crate::langs::check_website(&work);
        env.log.info("tests", out.lines().next().unwrap_or(""));
        transcript.push_str(&out);
        if !ok {
            let n = out.lines().filter(|l| l.starts_with("Broken link")).count();
            return finish(
                TestStatus::Failed,
                format!(
                    "{n} broken link{} between the site's files",
                    if n == 1 { "" } else { "s" }
                ),
                &transcript,
            );
        }
        ran.push(
            out.lines()
                .next()
                .unwrap_or("Checked the links")
                .to_string(),
        );
    }
    for step in &plan.steps {
        let refs: Vec<&str> = step.args.iter().map(|s| s.as_str()).collect();
        let label = format!("[{}] {}", stack.name(), step.label);
        let o = run_step_labelled(
            &work,
            &step.prog,
            &refs,
            env,
            &extra,
            &[],
            Some(&label),
            env.timeout_secs,
        );
        transcript.push_str(&format!("$ {}\n{}\n", o.command_line(), o.combined()));
        if o.cancelled {
            return finish(TestStatus::Cancelled, "Cancelled".into(), &transcript);
        }
        if !o.ok() {
            let what = if o.timed_out { "timed out" } else { "failed" };
            let counts = result_summary(&transcript)
                .or_else(|| junit_line(&work, &plan.junit))
                .map(|c| format!(" · {}", with_failed_names(c, &transcript)))
                .unwrap_or_default();
            // Packages that couldn't be downloaded: say so, it's not the code.
            let why = download_trouble(&transcript).unwrap_or("");
            return finish(
                TestStatus::Failed,
                format!("{} {what}{why}{counts}", step.label),
                &transcript,
            );
        }
        ran.push(step.label.clone());
    }
    let counts = result_summary(&transcript)
        .or_else(|| junit_line(&work, &plan.junit))
        .map(|c| format!(" · {c}"))
        .unwrap_or_default();
    finish(
        TestStatus::Passed,
        format!("Passed: {}{counts}", ran.join(", ")),
        &transcript,
    )
}

/// "12 tests passed, 1 skipped" from JUnit reports under `work`.
fn junit_line(work: &Path, dirs: &[PathBuf]) -> Option<String> {
    let full: Vec<PathBuf> = dirs.iter().map(|d| work.join(d)).collect();
    let (p, f, s) = crate::langs::junit_counts(&full)?;
    let mut out = if f == 0 {
        format!("{p} test{} passed", if p == 1 { "" } else { "s" })
    } else {
        format!("{p} passed, {f} failed")
    };
    if s > 0 {
        out.push_str(&format!(", {s} skipped"));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(log: &Logger) -> TestEnv<'_> {
        TestEnv {
            timeout_secs: 60,
            cancel: Arc::new(AtomicBool::new(false)),
            pass_env: false,
            log,
            build_cache: None,
            match_github: true,
            exact: false,
            clean_home: true,
            github_fonts: false,
            sandbox: false,
            offline: false,
            only_jobs: Vec::new(),
            containers: false,
        }
    }

    #[test]
    fn python_pass_and_fail() {
        if proc::which("python3").is_none() {
            return;
        }
        let log = Logger::new(None);
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("main.py"), "print('ok')\n").unwrap();
        let r = run_tests(d.path(), Stack::Python, &env(&log));
        assert_eq!(r.status, TestStatus::Passed, "{}", r.tail);
        std::fs::write(d.path().join("broken.py"), "def oops(:\n").unwrap();
        let r2 = run_tests(d.path(), Stack::Python, &env(&log));
        assert_eq!(r2.status, TestStatus::Failed);
    }

    #[test]
    fn extracts_result_counts() {
        let cargo = "running 3 tests\ntest result: ok. 3 passed; 0 failed; 0 ignored\nrunning 51\ntest result: ok. 51 passed; 0 failed; 0 ignored\n";
        assert_eq!(result_summary(cargo).as_deref(), Some("54 tests passed"));
        // Every pytest run in a job is added up (the last alone said "6 passed").
        let py = "== Tests\n1134 passed, 2 skipped in 100.01s (0:01:40)\n1123 passed, 9 skipped in 100.49s (0:01:40)\nAll checks passed: rust tests\n6 passed in 2.61s\n";
        assert_eq!(
            result_summary(py).as_deref(),
            Some("2263 passed, 11 skipped")
        );
        let banner = "===== 3 failed, 40 passed, 1 error in 2.10s =====\n";
        assert_eq!(
            result_summary(banner).as_deref(),
            Some("3 failed, 40 passed, 1 error")
        );
        assert_eq!(
            result_summary("=== 2 errors in 0.12s ===").as_deref(),
            Some("2 errors")
        );
        // The other languages' test runners.
        let cases = [
            ("[INFO] Tests run: 3, Failures: 0, Errors: 0, Skipped: 0, Time elapsed: 0.1 s - in a.ATest\n[INFO] Tests run: 3, Failures: 0, Errors: 0, Skipped: 0\n[INFO] Tests run: 4, Failures: 1, Errors: 0, Skipped: 1\n", "5 passed, 1 failed, 1 skipped"),
            ("100% tests passed, 0 tests failed out of 4\n", "4 tests passed"),
            ("75% tests passed, 1 tests failed out of 4\n", "3 passed, 1 failed"),
            ("Passed!  - Failed:     0, Passed:    12, Skipped:     1, Total:    13, Duration: 5 ms - app.Tests.dll (net8.0)\n", "12 tests passed, 1 skipped"),
            ("Test summary: total: 5, failed: 1, succeeded: 4, skipped: 0, duration: 1.2s\n", "4 passed, 1 failed"),
            ("Finished in 0.01 seconds\n7 examples, 1 failure, 2 pending\n", "4 passed, 1 failed, 2 skipped"),
            ("Finished in 0.0012s\n9 runs, 15 assertions, 0 failures, 0 errors, 1 skips\n", "8 tests passed, 1 skipped"),
            ("OK (6 tests, 9 assertions)\n", "6 tests passed"),
            ("Tests: 6, Assertions: 9, Failures: 2, Skipped: 1.\n", "3 passed, 2 failed, 1 skipped"),
            ("Test Suite 'A' passed\n\t Executed 2 tests, with 0 failures\nTest Suite 'All tests' passed\n\t Executed 5 tests, with 0 failures (0 unexpected)\n", "5 tests passed"),
            ("✔ Test run with 4 tests passed after 0.002 seconds.\n", "4 tests passed"),
            ("00:01 +7 ~1: All tests passed!\n", "7 tests passed, 1 skipped"),
            ("00:02 +5 -2: Some tests failed.\n", "5 passed, 2 failed"),
            ("Finished in 0.04 seconds\n1 doctest, 6 tests, 1 failure\n", "6 passed, 1 failed"),
            ("ok | 8 passed | 0 failed (12ms)\n", "8 tests passed"),
            ("\x1b[0m\x1b[32mok\x1b[0m | 1 passed | 0 failed \x1b[0m\x1b[38;5;245m(4ms)\x1b[0m\n", "1 test passed"),
            ("1/1 sample_c:add OK 0.00s\n\nOk:                1   \nExpected Fail:     0   \nFail:              0   \nSkipped:           0\n", "1 test passed"),
            ("FAILED | 3 passed | 1 failed | 2 ignored (9ms)\n", "3 passed, 1 failed, 2 skipped"),
            (" 10 pass\n 0 fail\n 21 expect() calls\nRan 10 tests across 2 files. [40.00ms]\n", "10 tests passed"),
        ];
        for (out, want) in cases {
            assert_eq!(result_summary(out).as_deref(), Some(want), "{out}");
        }
        // The same suite run twice by a check script is counted once.
        let suite = "test result: ok. 1 passed; 0 failed\ntest result: ok. 11 passed; 0 failed\ntest result: ok. 201 passed; 0 failed\ntest result: ok. 0 passed; 0 failed\n";
        assert_eq!(
            result_summary(&suite.repeat(2)).as_deref(),
            Some("213 tests passed (run twice)")
        );
        assert_eq!(
            result_summary("test result: FAILED. 3 passed; 1 failed\n").as_deref(),
            Some("3 passed, 1 failed")
        );
        let py = "....\n============ 4 passed, 1 failed in 0.12s ============\n";
        assert_eq!(result_summary(py).as_deref(), Some("1 failed, 4 passed"));
        assert_eq!(
            result_summary("Tests:       2 failed, 10 passed, 12 total").as_deref(),
            Some("2 failed, 10 passed, 12 total")
        );
        assert_eq!(
            result_summary("ok  \tgithub.com/x/y\t0.01s\nFAIL\tgithub.com/x/z").as_deref(),
            Some("1 package(s) passed, 1 failed")
        );
        assert_eq!(result_summary("nothing"), None);
    }

    #[test]
    fn names_failed_tests() {
        let cargo = "test a::ok_one ... ok\ntest instance::tests::lock_and_hand_off ... FAILED\ntest pipeline::tests::restage ... FAILED\n\nfailures:\n";
        assert_eq!(failed_tests(cargo), ["lock_and_hand_off", "restage"]);
        assert_eq!(
            with_failed_names("65 passed, 2 failed".into(), cargo),
            "65 passed, 2 failed: lock_and_hand_off, restage"
        );
        let py = "FAILED tests/test_x.py::test_parse - AssertionError\n";
        assert_eq!(failed_tests(py), ["test_parse"]);
        assert_eq!(failed_tests("--- FAIL: TestRoute (0.00s)\n"), ["TestRoute"]);
        let many: String = (0..8).map(|i| format!("test t{i} ... FAILED\n")).collect();
        assert!(with_failed_names("0 passed, 8 failed".into(), &many).ends_with("t4 (+3 more)"));
        assert_eq!(
            with_failed_names("3 passed, 0 failed".into(), "ok"),
            "3 passed, 0 failed"
        );
    }

    #[test]
    fn other_is_skipped_neutrally() {
        let log = Logger::new(None);
        let d = tempfile::tempdir().unwrap();
        let r = run_tests(d.path(), Stack::Other, &env(&log));
        assert_eq!(r.status, TestStatus::Skipped);
        assert!(r.passed_or_skipped());
    }

    #[test]
    fn runs_the_projects_github_steps() {
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(wf.join("ci.yml"), "on: [push]\nenv:\n  GREETING: hello\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - name: Check greeting\n        run: test \"$GREETING\" = hello && test \"$CI\" = true\n      - run: sudo apt-get install foo\n").unwrap();
        std::fs::write(d.path().join("main.py"), "print(1)\n").unwrap();
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Python, &env(&log));
        assert_eq!(r.status, TestStatus::Passed, "{} {}", r.summary, r.tail);
        assert!(
            r.summary.contains("Ran 1 of 2 GitHub steps here"),
            "{}",
            r.summary
        );
        assert!(r.tail.contains("installs system packages"), "{}", r.tail);
        // A failing GitHub step fails the check, named.
        std::fs::write(wf.join("ci.yml"), "on: [push]\njobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Lint\n        run: exit 3\n").unwrap();
        let r = run_tests(d.path(), Stack::Python, &env(&log));
        assert_eq!(r.status, TestStatus::Failed);
        assert!(
            r.summary.contains("GitHub step \"Lint\" failed"),
            "{}",
            r.summary
        );
    }

    #[test]
    fn a_refused_download_is_not_the_code() {
        let gradle = "> Could not GET 'https://repo.maven.apache.org/maven2/x.pom'.\n   > Received status code 429 from server: Too Many Requests";
        assert!(download_trouble(gradle).unwrap().contains("refused"));
        assert!(download_trouble("curl: (6) Could not resolve host: x")
            .unwrap()
            .contains("internet"));
        assert!(download_trouble("error: HTTP 502 from crates.io").is_some());
        assert!(download_trouble("assert 2 == 3\nFAILED test_x").is_none());
        assert!(download_trouble("expected 429 items, got 430").is_none());
    }

    /// Like GitHub's machines: C.UTF-8 sorting ("__init__.py" first) and
    /// UTC, whatever this computer's own language and time zone are.
    #[test]
    fn checks_sort_and_tell_time_like_github() {
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Sorted like GitHub\n        run: |\n          first=$(printf '%s\\n' engine.py __init__.py | sort | head -n 1)\n          test \"$first\" = __init__.py\n          test \"$LANG\" = C.UTF-8\n          test -z \"${LC_ALL:-}\"\n          test \"$(date +%Z)\" = UTC\n",
        )
        .unwrap();
        std::fs::write(d.path().join("main.py"), "print(1)\n").unwrap();
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Python, &env(&log));
        assert_eq!(r.status, TestStatus::Passed, "{} {}", r.summary, r.tail);
    }

    fn qt_like_project(check_step: &str) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            format!(
                "on: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - uses: actions/setup-python@v5\n      - name: Earlier step\n        run: echo EARLIER-OUTPUT\n      - name: Install Qt libraries\n        run: sudo apt-get install -y libegl1 libxkbcommon0\n{check_step}      - name: Install Python packages\n        run: pip install --user -r requirements.txt\n      - name: Uses the environment\n        run: test -n \"$VIRTUAL_ENV\" && command -v python | grep -q stowlock-venv\n      - name: Tests\n        run: QT_QPA_PLATFORM=offscreen stowlock-missing-tool -q\n"
            ),
        )
        .unwrap();
        std::fs::write(d.path().join("requirements.txt"), "# nothing to install\n").unwrap();
        std::fs::write(d.path().join("app.py"), "print(1)\n").unwrap();
        d
    }

    #[test]
    fn a_step_needing_a_github_only_install_cant_run_here() {
        let d = qt_like_project(
            "      - name: Check Qt libraries\n        run: |\n          echo 'libEGL.so.1: cannot open shared object file'\n          exit 1\n",
        );
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Python, &env(&log));
        // The later steps still ran; the library check is a note, not a failure.
        assert_eq!(r.status, TestStatus::Passed, "{}", r.summary);
        assert!(
            r.summary.contains("which aren't installed here"),
            "{}",
            r.summary
        );
        assert!(r.summary.contains("Install Qt libraries"), "{}", r.summary);
        assert!(
            r.tail.contains("Can't run here: [test] Check Qt libraries"),
            "{}",
            r.tail
        );
        assert!(
            r.hint.as_deref().unwrap_or("").contains("apt-get install"),
            "{:?}",
            r.hint
        );
        // Only the failing step's output in full; earlier steps as one line.
        assert!(!r.tail.contains("EARLIER-OUTPUT"), "{}", r.tail);
        assert!(r.tail.contains("Passed: [test] Earlier step"), "{}", r.tail);
        assert!(
            r.tail.contains("cannot open shared object file"),
            "{}",
            r.tail
        );
    }

    #[test]
    fn pip_installs_run_privately_and_a_missing_tool_cant_run_here() {
        if proc::run(
            "python3",
            &["-c", "import venv, ensurepip"],
            &Opts::default_timeout(),
        )
        .code
            != Some(0)
        {
            return;
        }
        let d = qt_like_project("");
        let cache = tempfile::tempdir().unwrap();
        let log = Logger::new(None);
        let mut e = env(&log);
        e.build_cache = Some(cache.path().to_path_buf());
        e.timeout_secs = 300;
        let r = run_tests(d.path(), Stack::Python, &e);
        // pip ran in StowLock's own environment, and later steps use it.
        assert!(
            cache.path().join("stowlock-venv/test/bin/python").exists(),
            "{} {}",
            r.summary,
            r.tail
        );
        assert!(
            r.tail.contains("Passed: [test] Install Python packages"),
            "{}",
            r.tail
        );
        assert!(
            r.tail.contains("Passed: [test] Uses the environment"),
            "{}",
            r.tail
        );
        // pytest isn't installed: can't run here, not "your tests failed".
        assert_eq!(r.status, TestStatus::Passed, "{}", r.summary);
        assert!(
            r.summary.contains("needs `stowlock-missing-tool`"),
            "{}",
            r.summary
        );
        assert!(
            r.summary.contains("Ran 3 of 5 GitHub steps here"),
            "{}",
            r.summary
        );
        assert_eq!(install_hint("pytest"), "pip install pytest");
        assert_eq!(install_hint("tsc"), "npm install -g typescript");
        assert_eq!(install_hint("jq"), "sudo pacman -S jq");
    }

    #[test]
    fn a_real_failure_after_a_skipped_install_still_fails() {
        let d = qt_like_project(
            "      - name: Lint\n        run: echo 'style problem in app.py' && exit 3\n",
        );
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Python, &env(&log));
        assert_eq!(r.status, TestStatus::Failed, "{}", r.summary);
        assert!(
            r.summary.contains("GitHub step \"Lint\" failed"),
            "{}",
            r.summary
        );
        assert!(
            r.hint
                .as_deref()
                .unwrap_or("")
                .contains("only runs on GitHub"),
            "{:?}",
            r.hint
        );
    }

    #[test]
    fn names_the_missing_command() {
        assert_eq!(
            missing_command("bash: line 1: pytest: command not found\n").as_deref(),
            Some("pytest")
        );
        assert_eq!(missing_command("all good").as_deref(), None);
    }

    fn one_step_project(run: &str) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            format!("on: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Install system libraries\n        run: sudo apt-get install -y libegl1\n      - name: Tests\n        run: |\n{}\n", run.lines().map(|l| format!("          {l}")).collect::<Vec<_>>().join("\n")),
        )
        .unwrap();
        std::fs::write(d.path().join("app.py"), "print(1)\n").unwrap();
        d
    }

    #[test]
    fn only_failing_tests_with_text_that_doesnt_fit_are_font_differences() {
        assert!(font_related(
            "('tile', 'text cut off', 'tilename', 'Broadcast', 87, 75)"
        ));
        assert!(!font_related("FAILED: self-test: the program wasn't built"));
        assert!(!font_related("test fonts::loads_bundled_inter ... ok"));
        // A passing test with "glyph" in its name isn't a font failure.
        assert!(!font_related(
            "test ui::tests::every_glyph_is_in_the_fonts ... ok\ntest app::x ... FAILED\npanicked at src/app/ui_tests.rs:545:5"
        ));
        assert!(font_related(
            "test ui::tests::label_fits ... FAILED\nthe text doesn't fit"
        ));
        assert!(!font_related("warning: integer overflow"));
    }

    #[test]
    fn sandboxed_github_steps_see_only_the_project_and_its_tools() {
        if !crate::sandbox::available() {
            return;
        }
        let home = crate::util::home_dir();
        let secret = home.join(".stowlock-sandbox-test-secret");
        std::fs::write(&secret, "private").unwrap();
        let d = one_step_project(&format!(
            "test ! -e {}\ntouch made-in-sandbox\nmkdir -p \"$CARGO_TARGET_DIR/release\" && echo hi > ./target/release/app\ntest \"$(ls /proc | grep -c '^[0-9]')\" -le 6\necho \"1 passed\"",
            secret.display()
        ));
        let cache = tempfile::tempdir().unwrap();
        let log = Logger::new(None);
        let mut e = env(&log);
        e.build_cache = Some(cache.path().join("builds/demo"));
        e.sandbox = true;
        let r = run_tests(d.path(), Stack::Python, &e);
        let _ = std::fs::remove_file(&secret);
        assert_eq!(r.status, TestStatus::Passed, "{} {}", r.summary, r.tail);
        assert!(d.path().join("made-in-sandbox").exists());
        assert!(cache.path().join("builds/demo/release/app").exists());
    }

    #[test]
    fn files_the_environment_points_at_stay_readable_in_the_sandbox() {
        // From a real run: pip needed a certificate bundle in the home folder
        // that SSL_CERT_FILE pointed to, and the sandbox had hidden it.
        let home = crate::util::home_dir();
        let bundle = home.join(".stowlock-test-ca-bundle.crt");
        std::fs::write(&bundle, "cert").unwrap();
        let log = Logger::new(None);
        let mut e = env(&log);
        let cache = tempfile::tempdir().unwrap();
        e.build_cache = Some(cache.path().join("builds/demo"));
        e.sandbox = true;
        let extra = vec![("SSL_CERT_FILE".to_string(), bundle.display().to_string())];
        let sb = sandbox_for(&e, &extra);
        let _ = std::fs::remove_file(&bundle);
        if let Some(sb) = sb {
            assert!(sb.readable.contains(&bundle), "{:?}", sb.readable);
            assert!(!sb.readable.contains(&home), "never the whole home folder");
        }
    }

    #[test]
    fn a_step_stopped_by_the_sandbox_says_so() {
        if !crate::sandbox::available() {
            return;
        }
        let d = one_step_project("touch /usr/stowlock-not-allowed\necho \"1 passed\"");
        let cache = tempfile::tempdir().unwrap();
        let log = Logger::new(None);
        let mut e = env(&log);
        e.build_cache = Some(cache.path().join("builds/demo"));
        e.sandbox = true;
        let r = run_tests(d.path(), Stack::Python, &e);
        assert_eq!(r.status, TestStatus::Failed);
        // Running as root here can make /usr writable outside; inside it's read-only.
        assert!(
            r.hint.as_deref().unwrap_or("").contains("sandbox"),
            "{:?} {}",
            r.hint,
            r.tail
        );
    }

    #[test]
    fn scripts_find_the_build_in_target() {
        // Like CachyPlay: the check script runs ./target/release/<app>, while
        // StowLock builds in its cache. ./target must lead to the build during
        // the check, and be gone after (never committed).
        let d = one_step_project(
            "mkdir -p \"$CARGO_TARGET_DIR/release\" && echo built > \"$CARGO_TARGET_DIR/release/app\"\ncat ./target/release/app\necho \"1 passed\"",
        );
        let cache = tempfile::tempdir().unwrap();
        let log = Logger::new(None);
        let mut e = env(&log);
        e.build_cache = Some(cache.path().join("build"));
        let r = run_tests(d.path(), Stack::Python, &e);
        assert_eq!(r.status, TestStatus::Passed, "{} {}", r.summary, r.tail);
        // (cat would have failed the step if ./target didn't lead to the build.)
        assert!(
            !d.path().join("target").exists(),
            "./target is removed after the check"
        );
        assert!(!d.path().join("target").is_symlink());
        // A real ./target of the project's own is left alone and used.
        std::fs::create_dir_all(d.path().join("target/release")).unwrap();
        let r = run_tests(d.path(), Stack::Python, &e);
        assert!(d.path().join("target").is_dir() && !d.path().join("target").is_symlink());
        let _ = r;
    }

    #[test]
    fn github_fonts_offers_only_dejavu() {
        // A fake system font folder: DejaVu plus a font GitHub doesn't have.
        let sys = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(sys.path().join("TTF")).unwrap();
        for f in [
            "DejaVuSans.ttf",
            "DejaVuSans-Bold.ttf",
            "DejaVuMathTeXGyre.ttf",
            "LiberationSans-Regular.ttf",
            "Inter-Regular.ttf",
            "NotoSans-Regular.ttf",
        ] {
            std::fs::write(sys.path().join("TTF").join(f), b"font").unwrap();
        }
        let cache = tempfile::tempdir().unwrap();
        let log = Logger::new(None);
        let mut e = env(&log);
        e.build_cache = Some(cache.path().to_path_buf());
        let conf = github_fonts_conf(cache.path(), &e, sys.path()).unwrap();
        let text = std::fs::read_to_string(&conf).unwrap();
        let only = cache.path().join("stowlock-fonts/dejavu");
        assert!(text.contains(&only.display().to_string()), "{text}");
        let mut names: Vec<String> = std::fs::read_dir(&only)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "DejaVuSans-Bold.ttf",
                "DejaVuSans.ttf",
                "LiberationSans-Regular.ttf"
            ]
        );
        // With the real fontconfig: only DejaVu, and other families fall back to it.
        if proc::which("fc-match").is_some() {
            let real = tempfile::tempdir().unwrap();
            let fonts = dejavu_fonts(Path::new("/usr/share/fonts"));
            if !fonts.is_empty() {
                let mut e2 = env(&log);
                e2.build_cache = Some(real.path().to_path_buf());
                let conf =
                    github_fonts_conf(real.path(), &e2, Path::new("/usr/share/fonts")).unwrap();
                for (asked, want) in [("Inter", "DejaVu Sans"), ("monospace", "DejaVu Sans Mono")] {
                    let o = std::process::Command::new("fc-match")
                        .arg(asked)
                        .env("FONTCONFIG_FILE", &conf)
                        .output()
                        .unwrap();
                    let got = String::from_utf8_lossy(&o.stdout).to_string();
                    assert!(got.contains(&format!("\"{want}\"")), "{asked}: {got}");
                }
            }
        }
        // Without DejaVu there's nothing to limit to.
        let empty = tempfile::tempdir().unwrap();
        assert!(github_fonts_conf(cache.path(), &e, empty.path()).is_none());
    }

    #[test]
    fn a_text_cut_off_failure_with_github_fonts_is_called_a_font_difference() {
        if !has_dejavu(Path::new("/usr/share/fonts")) {
            return;
        }
        let d = one_step_project(
            "test -n \"$FONTCONFIG_FILE\" && grep -q stowlock-fonts \"$FONTCONFIG_FILE\" || { echo no-font-limit; exit 2; }\necho \"E  AssertionError: ('tile', 'text cut off', 'tilename', 'Broadcast', 87, 75)\"\necho \"1 failed, 1190 passed in 2.1s\"\nexit 1",
        );
        let cache = tempfile::tempdir().unwrap();
        let log = Logger::new(None);
        let mut e = env(&log);
        e.build_cache = Some(cache.path().to_path_buf());
        e.github_fonts = true;
        let r = run_tests(d.path(), Stack::Python, &e);
        assert_eq!(r.status, TestStatus::Failed);
        assert!(!r.tail.contains("no-font-limit"), "{}", r.tail);
        assert!(r.summary.contains(FONT_SPECIFIC), "{}", r.summary);
        assert!(!r.summary.contains(MACHINE_SPECIFIC), "{}", r.summary);
        assert!(
            r.hint.as_deref().unwrap_or("").contains("DejaVu"),
            "{:?}",
            r.hint
        );
    }

    #[test]
    fn github_steps_get_a_fresh_home_without_the_desktop_session() {
        std::env::set_var("WAYLAND_DISPLAY", "wayland-test-0");
        let real = std::env::var("HOME").unwrap();
        // Where the real Rust cache is (kept as it is, even in a fresh home).
        let cargo_home = std::env::var("CARGO_HOME").unwrap_or_else(|_| format!("{real}/.cargo"));
        let d = one_step_project(&format!(
            "test \"$HOME\" != \"{real}\"\ntest -d \"$XDG_CONFIG_HOME\"\ntest -z \"${{WAYLAND_DISPLAY:-}}\"\ntest -z \"${{DBUS_SESSION_BUS_ADDRESS:-}}\"\ntest \"$CARGO_HOME\" = \"{cargo_home}\""
        ));
        let cache = tempfile::tempdir().unwrap();
        let log = Logger::new(None);
        let mut e = env(&log);
        e.build_cache = Some(cache.path().to_path_buf());
        let r = run_tests(d.path(), Stack::Python, &e);
        assert_eq!(r.status, TestStatus::Passed, "{} {}", r.summary, r.tail);
        // Off: the real session is seen.
        let d = one_step_project("test -n \"${WAYLAND_DISPLAY:-}\"");
        e.clean_home = false;
        let r = run_tests(d.path(), Stack::Python, &e);
        assert_eq!(r.status, TestStatus::Passed, "{} {}", r.summary, r.tail);
    }

    #[test]
    fn failures_about_this_computer_are_flagged() {
        let d = one_step_project(
            "echo \"E  Left over: a demo program is still running (process 2206: /x/.venv/bin/python -m demo --minimized)\"\necho \"1 failed, 10 passed, 2 skipped in 0.52s\"\nexit 1",
        );
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Python, &env(&log));
        assert_eq!(r.status, TestStatus::Failed);
        assert!(r.summary.contains(MACHINE_SPECIFIC), "{}", r.summary);
        assert!(
            r.summary.contains("1 failed, 10 passed"),
            "pytest -q counts: {}",
            r.summary
        );
        assert!(
            r.hint.as_deref().unwrap_or("").contains("running copy"),
            "{:?}",
            r.hint
        );
    }

    #[test]
    fn a_panic_inside_a_rust_library_isnt_about_this_computer() {
        // From a real report: a test failed inside egui_kittest, whose source
        // lives under ~/.cargo/registry. That's a real failure, not this computer.
        let home = std::env::var("HOME").unwrap();
        let d = tempfile::tempdir().unwrap();
        let log = Logger::new(None);
        let e = env(&log);
        let lib = format!(
            "thread 'ui' panicked at {home}/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/egui_kittest-0.37.0/src/lib.rs:520:18:\n5 widget(s) lack accessible name"
        );
        assert!(!machine_specific(&lib, d.path(), &e), "{lib}");
        let mine = format!("Error: can't read {home}/Documents/settings.json");
        assert!(machine_specific(&mine, d.path(), &e), "{mine}");
    }

    #[test]
    fn no_install_note_when_the_tests_ran() {
        // Like the glass test: tests ran and mostly passed after a GitHub-only
        // install step, so that step clearly wasn't the cause.
        let d = one_step_project(
            "echo \"E  assert False\"\necho \"1 failed, 1158 passed, 6 skipped in 111.63s\"\nexit 1",
        );
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Python, &env(&log));
        assert_eq!(r.status, TestStatus::Failed);
        assert!(!r.summary.contains(MACHINE_SPECIFIC), "{}", r.summary);
        assert_eq!(r.hint, None, "{:?}", r.hint);
        // Nothing ran: the note still helps.
        let d = one_step_project("echo 'segfault while loading'\nexit 1");
        let r = run_tests(d.path(), Stack::Python, &env(&log));
        assert!(
            r.hint
                .as_deref()
                .unwrap_or("")
                .contains("Install system libraries"),
            "{:?}",
            r.hint
        );
    }

    #[test]
    fn a_heading_that_says_not_installed_doesnt_hide_a_failure() {
        // From a beta.8 report: the project's test script prints which engine
        // it tests ("the Rust engine is not installed"), then fails. That was
        // filed as "can't run here", and the job showed as passed.
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Run the tests\n        run: |\n          echo '== Tests (Python engine; the Rust engine is not installed for python3)'\n          echo 'Qt libraries check: libQt6Widgets.so.6 is too old'\n          exit 1\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Lint\n        run: echo fine\n",
        )
        .unwrap();
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Python, &env(&log));
        assert_eq!(r.status, TestStatus::Failed, "{}", r.summary);
        assert!(r.summary.contains("test failed"), "{}", r.summary);
        assert!(!r.summary.contains("test passed"), "{}", r.summary);
        // A tool that's really missing, at the end, still can't run here.
        assert!(stopped_for_missing_tool(
            "test result: ok. 3 passed\nCheck failed: shellcheck isn't installed."
        ));
        assert!(!stopped_for_missing_tool(
            "== Tests (the Rust engine is not installed)\nsomething broke"
        ));
    }

    #[test]
    fn a_missing_lint_tool_doesnt_stop_the_other_steps() {
        // Like the shellcheck report: tests pass, one lint step needs a tool
        // this computer doesn't have, and the steps after it still run.
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Tests\n        run: |\n          echo 'test result: ok. 162 passed; 0 failed; 0 ignored'\n      - name: Check the install and release scripts\n        run: |\n          sh -n install.sh\n          stowlock-shellcheck-not-here install.sh\n      - name: Later step\n        run: touch later-step-ran\n",
        )
        .unwrap();
        std::fs::write(d.path().join("install.sh"), "#!/bin/sh\necho hi\n").unwrap();
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Rust, &env(&log));
        assert_eq!(r.status, TestStatus::Passed, "{}", r.summary);
        assert!(
            r.summary
                .starts_with("Passed: Ran 2 of 3 GitHub steps here"),
            "{}",
            r.summary
        );
        assert!(r.summary.contains("162 tests passed"), "{}", r.summary);
        assert!(
            r.summary
                .contains("1 step needs `stowlock-shellcheck-not-here`, which isn't installed here · GitHub runs it"),
            "{}",
            r.summary
        );
        assert!(
            d.path().join("later-step-ran").exists(),
            "stopped at the missing tool"
        );
        assert_eq!(
            r.hint.as_deref(),
            Some("sudo pacman -S stowlock-shellcheck-not-here")
        );
    }

    fn check_script_project(script: &str) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  test:\n    name: Tests (Ubuntu)\n    runs-on: ubuntu-latest\n    steps:\n      - name: Run scripts/check.sh (shell scripts, fmt, clippy, tests)\n        run: sh scripts/check.sh\n",
        )
        .unwrap();
        std::fs::create_dir_all(d.path().join("scripts")).unwrap();
        std::fs::write(d.path().join("scripts/check.sh"), script).unwrap();
        d
    }

    #[test]
    fn a_check_script_that_stops_for_a_missing_tool_cant_run_here() {
        // Like the report: the project's own check.sh stops (exit 1, in red)
        // because shellcheck isn't installed.
        let d = check_script_project(
            "echo 'test result: ok. 162 passed; 0 failed; 0 ignored'\nprintf '\\033[1;31mCheck failed:\\033[0m shellcheck isn'\\''t installed. Install it with: pip install shellcheck-py==0.11.0.1\\n'\nexit 1\n",
        );
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Rust, &env(&log));
        assert_eq!(r.status, TestStatus::Skipped, "{}", r.summary);
        assert!(r.summary.contains("needs `shellcheck`"), "{}", r.summary);
        assert!(r.summary.contains("162 tests passed"), "{}", r.summary);
        assert_eq!(
            r.hint.as_deref(),
            Some("pip install shellcheck-py==0.11.0.1")
        );
        assert!(
            !r.tail.contains('\u{1b}'),
            "colour codes left in: {:?}",
            r.tail
        );
    }

    #[test]
    fn a_real_failure_with_a_missing_tool_message_still_fails() {
        let d = check_script_project(
            "echo 'test result: FAILED. 160 passed; 2 failed; 0 ignored'\necho 'cargo-audit is not installed'\nexit 1\n",
        );
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Rust, &env(&log));
        assert_eq!(r.status, TestStatus::Failed, "{}", r.summary);
    }

    #[test]
    fn names_tools_from_not_installed_messages() {
        assert_eq!(
            named_missing_tool("Check failed: shellcheck isn't installed. Install it with: pip install shellcheck-py==1.0.").0.as_deref(),
            Some("shellcheck")
        );
        assert_eq!(
            named_missing_tool("error: no such command: `audit`")
                .0
                .as_deref(),
            Some("cargo-audit")
        );
    }

    #[test]
    fn a_formatting_diff_that_mentions_a_missing_tool_still_fails() {
        // The diff's own text said "no such command"; that's code, not a
        // missing tool, and after a GitHub-only install step it must still fail.
        let d = one_step_project(
            "echo 'Diff in /p/src/x.rs at line 3:'\necho '-    named(\"error: no such command: audit\")'\nexit 1",
        );
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Rust, &env(&log));
        assert_eq!(r.status, TestStatus::Failed, "{}", r.summary);
        assert_eq!(r.hint, None, "{:?}", r.hint);
    }

    #[test]
    fn exit_code_3_means_tools_missing() {
        // The House Standard check.sh: tools first, every missing one listed,
        // exit 3 when only tools are missing.
        let d = check_script_project(
            "echo 'Missing tools (nothing was checked):'\necho '  - cargo-audit'\necho '  - rustup'\necho 'Install them with: sudo pacman -S --needed cargo-audit rustup'\nexit 3\n",
        );
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Rust, &env(&log));
        assert_eq!(r.status, TestStatus::Skipped, "{}", r.summary);
        assert!(r.summary.starts_with("Can't run here"), "{}", r.summary);
        assert_eq!(
            r.hint.as_deref(),
            Some("sudo pacman -S --needed cargo-audit rustup")
        );
        // Named from the script's own pacman line, not guessed.
        assert!(
            r.summary.contains("`cargo-audit`, `rustup`"),
            "{}",
            r.summary
        );
        // The list shows in full.
        assert!(
            r.tail.contains("- cargo-audit") && r.tail.contains("- rustup"),
            "{}",
            r.tail
        );
    }

    #[test]
    fn rustup_without_a_chosen_version_is_named() {
        let d = check_script_project(
            "echo 'error: rustup could not choose a version of cargo to run, because one wasn'\\''t specified explicitly, and no default is configured.'\nexit 1\n",
        );
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Rust, &env(&log));
        assert_eq!(r.status, TestStatus::Skipped, "{}", r.summary);
        assert!(
            r.summary.contains("rustup has none chosen"),
            "{}",
            r.summary
        );
        assert_eq!(r.hint.as_deref(), Some("rustup default stable"));
    }

    #[test]
    fn needed_tools_are_named_whatever_the_wording() {
        assert_eq!(
            named_missing_tool("FAILED: shellcheck 0.11.0 is needed (found: none). Install it with: pip install shellcheck-py==0.11.0.1").0.as_deref(),
            Some("shellcheck")
        );
        assert_eq!(
            named_missing_tool("Check failed: cargo-audit isn't installed. Install it with: cargo install cargo-audit --locked").1.as_deref(),
            Some("cargo install cargo-audit --locked")
        );
    }

    #[test]
    fn cargo_tools_you_have_arent_built_again() {
        // `sh` is on every computer, so this "install" must be skipped (and
        // needs no network), then the next step runs.
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Install tools\n        run: |\n          cargo install sh --locked\n          echo \"$HOME/.cargo/bin\" >> \"$GITHUB_PATH\"\n      - name: Tests\n        run: test -n \"$CARGO_INSTALL_ROOT\" || echo ok\n",
        )
        .unwrap();
        let cache = tempfile::tempdir().unwrap();
        let log = Logger::new(None);
        let mut e = env(&log);
        e.build_cache = Some(cache.path().join("proj"));
        let r = run_tests(d.path(), Stack::Rust, &e);
        assert_eq!(r.status, TestStatus::Passed, "{} {}", r.summary, r.tail);
        assert!(
            r.tail
                .contains("Passed: [t] Install tools (here: StowLock's own tools folder)"),
            "{}",
            r.tail
        );
    }

    #[test]
    fn a_check_script_runs_when_the_workflow_cant() {
        // Only a container job (GitHub-only), but the project has check.sh.
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  arch:\n    runs-on: ubuntu-latest\n    container: archlinux:latest\n    steps:\n      - run: sh scripts/check.sh\n",
        )
        .unwrap();
        std::fs::create_dir_all(d.path().join("scripts")).unwrap();
        std::fs::write(
            d.path().join("scripts/check.sh"),
            "touch check-ran\necho 'test result: ok. 5 passed; 0 failed'\n",
        )
        .unwrap();
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Other, &env(&log));
        assert_eq!(r.status, TestStatus::Passed, "{} {}", r.summary, r.tail);
        assert!(d.path().join("check-ran").exists());
        assert!(
            r.summary.contains("\"arch\" runs only on GitHub"),
            "{}",
            r.summary
        );
        // Without check.sh: never "no tests", but what GitHub runs.
        std::fs::remove_file(d.path().join("scripts/check.sh")).unwrap();
        let r = run_tests(d.path(), Stack::Other, &env(&log));
        assert_eq!(r.status, TestStatus::Skipped);
        assert!(r.summary.contains("need GitHub"), "{}", r.summary);
    }

    #[test]
    fn a_lint_failure_is_a_real_failure() {
        // Lint errors have no error[E…] code; "could not compile" still makes
        // it a real failure, with no "comes after a GitHub-only step" note.
        let d = one_step_project(
            "echo 'error: this expression creates a reference which is immediately dereferenced'\necho 'error: could not compile `demo` (bin \"demo\" test) due to 1 previous error'\nexit 101",
        );
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Rust, &env(&log));
        assert_eq!(r.status, TestStatus::Failed, "{}", r.summary);
        assert_eq!(r.hint, None, "{:?}", r.hint);
    }

    #[test]
    fn exit_3_names_the_scripts_packages_not_an_earlier_step() {
        // Like the report: an "Install Rust" step only GitHub runs comes
        // first, but the script says the missing tool is shellcheck.
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Install Rust (pinned)\n        run: rustup toolchain install stable\n      - name: Run scripts/check.sh\n        run: sh scripts/check.sh\n",
        )
        .unwrap();
        std::fs::create_dir_all(d.path().join("scripts")).unwrap();
        std::fs::write(
            d.path().join("scripts/check.sh"),
            "echo 'Missing tools:'\necho '    sudo pacman -S --needed shellcheck'\nexit 3\n",
        )
        .unwrap();
        let log = Logger::new(None);
        let r = run_tests(d.path(), Stack::Rust, &env(&log));
        assert!(r.summary.contains("needs `shellcheck`"), "{}", r.summary);
        assert!(!r.summary.contains("Install Rust"), "{}", r.summary);
    }

    #[test]
    fn reads_package_names_from_a_pacman_command() {
        assert_eq!(
            pacman_packages("sudo pacman -S --needed shellcheck cargo-audit"),
            ["shellcheck", "cargo-audit"]
        );
        assert_eq!(pacman_packages("sudo pacman -Syu"), Vec::<String>::new());
    }

    #[test]
    fn each_check_gets_a_fresh_python_environment() {
        if proc::run(
            "python3",
            &["-c", "import venv, ensurepip"],
            &Opts::default_timeout(),
        )
        .code
            != Some(0)
        {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - run: pip install -r requirements.txt\n      - name: Nothing left from last time\n        run: test ! -e \"$VIRTUAL_ENV/stale-from-last-check\"\n",
        )
        .unwrap();
        std::fs::write(d.path().join("requirements.txt"), "# none\n").unwrap();
        let cache = tempfile::tempdir().unwrap();
        let log = Logger::new(None);
        let mut e = env(&log);
        e.build_cache = Some(cache.path().to_path_buf());
        e.timeout_secs = 300;
        assert_eq!(
            run_tests(d.path(), Stack::Python, &e).status,
            TestStatus::Passed
        );
        // Something an earlier check left in the environment…
        std::fs::write(
            cache.path().join("stowlock-venv/t/stale-from-last-check"),
            "old build",
        )
        .unwrap();
        // …is gone by the next check.
        let r = run_tests(d.path(), Stack::Python, &e);
        assert_eq!(r.status, TestStatus::Passed, "{} {}", r.summary, r.tail);
    }

    #[test]
    fn installed_programs_come_last_in_checks() {
        let home = crate::util::home_dir();
        let p = proc::checks_path();
        let parts: Vec<&str> = p.split(':').collect();
        let local = home.join(".local/bin").display().to_string();
        let i = parts.iter().position(|s| *s == local).unwrap();
        let usr = parts.iter().position(|s| *s == "/usr/bin").unwrap();
        assert!(usr < i, "{p}");
    }

    #[test]
    fn a_failing_job_doesnt_stop_the_others_and_each_job_starts_clean() {
        // Like Sluice: the "test" job fails, the "rust" job still runs, and
        // the jobs don't share a home folder.
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Leave a mark\n        run: touch \"$HOME/from-test-job\"\n      - name: Tests\n        run: |\n          echo '1 failed, 10 passed in 0.5s'\n          exit 1\n      - name: After the failure\n        run: touch after-failure-ran\n  rust:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Engine tests\n        run: |\n          test ! -e \"$HOME/from-test-job\"\n          touch rust-job-ran\n          echo 'test result: ok. 5 passed; 0 failed'\n",
        )
        .unwrap();
        let cache = tempfile::tempdir().unwrap();
        let log = Logger::new(None);
        let mut e = env(&log);
        e.build_cache = Some(cache.path().to_path_buf());
        let r = run_tests(d.path(), Stack::Rust, &e);
        assert_eq!(r.status, TestStatus::Failed, "{}", r.summary);
        assert!(
            d.path().join("rust-job-ran").exists(),
            "the rust job didn't run: {}",
            r.tail
        );
        assert!(
            !d.path().join("after-failure-ran").exists(),
            "the failed job kept going"
        );
        assert!(
            r.summary.contains("GitHub step \"Tests\" failed"),
            "{}",
            r.summary
        );
        assert!(
            r.summary.contains("jobs: test failed, rust passed"),
            "{}",
            r.summary
        );
        assert!(
            r.tail.contains("Not run: [test] After the failure"),
            "{}",
            r.tail
        );
        assert_eq!(failed_jobs(&r.tail), ["test"]);
        // Re-check only the failed job: the other one doesn't run again.
        std::fs::remove_file(d.path().join("rust-job-ran")).unwrap();
        e.only_jobs = vec!["test".into()];
        let r = run_tests(d.path(), Stack::Rust, &e);
        assert_eq!(r.status, TestStatus::Failed);
        assert!(
            !d.path().join("rust-job-ran").exists(),
            "only the chosen job ran"
        );
        // The job left out isn't said to be broken or unable to run.
        assert!(r.summary.contains("rust not re-checked"), "{}", r.summary);
        assert!(!r.summary.contains("couldn't run here"), "{}", r.summary);
        assert!(
            r.summary.contains("GitHub step \"Tests\" failed"),
            "{}",
            r.summary
        );
    }

    #[test]
    fn a_sandboxed_check_shows_its_own_command() {
        if proc::which("python3").is_none() || !crate::sandbox::available() {
            return;
        }
        let log = Logger::new(None);
        let d = tempfile::tempdir().unwrap();
        let project = d.path().join("project");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("main.py"), "print('ok')\n").unwrap();
        let mut e = env(&log);
        e.sandbox = true;
        e.build_cache = Some(d.path().join("builds").join("project"));
        let r = run_tests(&project, Stack::Python, &e);
        assert_eq!(r.status, TestStatus::Passed, "{}", r.tail);
        for text in [&r.summary, &r.tail, &log.text()] {
            assert!(
                !text.contains("bwrap") && !text.contains("--ro-bind"),
                "the sandbox's own command is showing: {text}"
            );
        }
        assert!(r.summary.contains("python"), "{}", r.summary);
    }

    #[test]
    fn the_sandbox_shows_tools_and_certificates_only() {
        if !crate::sandbox::available() {
            return;
        }
        let log = Logger::new(None);
        let d = tempfile::tempdir().unwrap();
        let home = crate::util::home_dir();
        let mut e = env(&log);
        e.sandbox = true;
        e.build_cache = Some(d.path().join("builds").join("p"));
        // Variables that point into the home folder: only a certificate one
        // makes its file visible.
        let secret = home.join(".stowlock-test-kubeconfig");
        let cert = home.join(".stowlock-test-ca.pem");
        if std::fs::write(&secret, "x").is_err() || std::fs::write(&cert, "x").is_err() {
            return;
        }
        let extra = vec![
            ("KUBECONFIG".to_string(), secret.display().to_string()),
            ("GNUPGHOME".to_string(), home.display().to_string()),
            ("SSL_CERT_FILE".to_string(), cert.display().to_string()),
        ];
        let sb = sandbox_for(&e, &extra).expect("a sandbox");
        let _ = std::fs::remove_file(&secret);
        let _ = std::fs::remove_file(&cert);
        assert!(!sb.readable.contains(&secret), "KUBECONFIG is readable");
        assert!(!sb.readable.contains(&home), "the whole home is readable");
        assert!(sb.readable.contains(&cert), "the certificate file isn't");
        // Tools are read-only; only download caches can be written.
        let cargo = std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".cargo"));
        // ~/.cargo can be written (cargo audit's database and lock file),
        // but its programs and settings are locked.
        assert!(sb.writable.contains(&cargo));
        assert!(!sb.writable.iter().any(|w| w.ends_with("bin")));
        assert!(sb.locked.contains(&cargo.join("bin")));
        assert!(sb.locked.contains(&cargo.join("config.toml")));
        assert!(!sb.writable.iter().any(|w| w.ends_with(".rustup")));
    }

    #[test]
    fn cargo_audit_can_keep_its_database_but_not_change_tools() {
        if !crate::sandbox::available() {
            return;
        }
        let log = Logger::new(None);
        let d = tempfile::tempdir().unwrap();
        // A pretend ~/.cargo, so the real one is never touched.
        let cargo = d.path().join("cargo-home");
        std::fs::create_dir_all(cargo.join("bin")).unwrap();
        std::fs::write(cargo.join("bin/tool"), "real").unwrap();
        let project = d.path().join("p");
        std::fs::create_dir_all(&project).unwrap();
        let mut e = env(&log);
        e.sandbox = true;
        e.build_cache = Some(d.path().join("builds").join("p"));
        let extra = vec![("CARGO_HOME".to_string(), cargo.display().to_string())];
        let sb = sandbox_for(&e, &extra).expect("a sandbox");
        // What cargo audit does: a database folder and a lock file beside it.
        let script = format!(
            "mkdir -p {c}/advisory-db && echo db > {c}/advisory-db/x && : > {c}/advisory-db.lock && echo ok; echo swapped > {c}/bin/tool 2>/dev/null || echo locked",
            c = cargo.display()
        );
        let a = sb.wrap(&project, "sh", &["-c", &script]);
        let args: Vec<&str> = a.iter().map(String::as_str).collect();
        let o = proc::run("bwrap", &args, &proc::Opts::default_timeout());
        assert!(o.stdout.contains("ok"), "{}", o.combined());
        assert!(o.stdout.contains("locked"), "{}", o.combined());
        assert!(cargo.join("advisory-db.lock").exists());
        assert_eq!(
            std::fs::read_to_string(cargo.join("bin/tool")).unwrap(),
            "real"
        );
    }

    #[test]
    fn a_sandbox_refusal_is_recognised() {
        for msg in [
            "error: couldn't fetch advisory database: failed to obtain lock file\n  -> attempted to take an exclusive lock on a read-only path",
            "touch: cannot touch '/x': Read-only file system",
            "Error: EROFS: read-only file system, open '/a'",
        ] {
            assert!(crate::sandbox::blocked(msg), "{msg}");
        }
        assert!(!crate::sandbox::blocked("test result: FAILED. 1 failed"));
    }

    #[test]
    fn the_build_cache_link_stays_out_of_git() {
        if proc::which("git").is_none() {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("project");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(crate::git::git(&dir, &["init", "-b", "main"]).ok());
        // StowLock's own Rust template: a folder pattern, which a link
        // doesn't match.
        std::fs::write(dir.join(".gitignore"), "/target/\n").unwrap();
        std::fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
        let before = crate::git::status_lines(&dir);
        {
            let _link = TargetLink::make(&dir, &d.path().join("cache")).expect("a link");
            assert!(dir.join("target").is_symlink());
            assert_eq!(
                crate::git::status_lines(&dir),
                before,
                "the link shows as a new file"
            );
        }
        assert!(!dir.join("target").exists());
        let exclude = std::fs::read_to_string(dir.join(".git/info/exclude")).unwrap_or_default();
        assert!(!exclude.contains("/target"), "left behind: {exclude}");
    }

    #[test]
    fn a_container_job_runs_with_podman() {
        // Only where podman and a local test image are set up (not on GitHub).
        let image = "localhost/stowlock-test:latest";
        if !containers_available()
            || !proc::run(
                "podman",
                &["image", "exists", image],
                &proc::Opts::default_timeout(),
            )
            .ok()
        {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            format!("on: [push]\njobs:\n  box:\n    runs-on: ubuntu-latest\n    container: {image}\n    steps:\n      - uses: actions/checkout@v4\n      - name: Hello\n        run: echo hello from the box > made-inside.txt\n      - name: Breaks\n        run: echo about to fail; false\n"),
        )
        .unwrap();
        let log = Logger::new(None);
        let mut e = env(&log);
        e.containers = true;
        let r = run_tests(d.path(), Stack::Other, &e);
        assert_eq!(r.status, TestStatus::Failed, "{}", r.tail);
        assert!(r.tail.contains("Failed: [box] Breaks"), "{}", r.tail);
        assert_eq!(
            std::fs::read_to_string(d.path().join("made-inside.txt"))
                .unwrap()
                .trim(),
            "hello from the box"
        );
    }
}
