// SPDX-License-Identifier: GPL-3.0-or-later
//! Why a check or a GitHub build failed, in a few plain words, when what it
//! printed says so. Anything unclear is None: the headline then stays with
//! what's certain ("A check failed in the test job").

use crate::preflight;

/// The headline for a failure, from its output. `jobs` is how many jobs
/// failed: with several, one job's reason isn't the whole story.
pub fn of(summary: &str, output: &str, jobs: usize) -> Option<String> {
    if summary.contains(preflight::TIME_LIMIT) {
        return Some("The checks ran out of time".into());
    }
    // (Its own banner says what this is.)
    if jobs > 1 || summary.contains(preflight::SANDBOX_BLOCKED) {
        return None;
    }
    let lines = crate::logbook::messages(output);
    let text = lines.join("\n");
    let limit = crate::re!(
        r"(?m)(ran past its workflow's \d+ min limit|has exceeded the maximum execution time)"
    );
    if limit.is_match(summary) || limit.is_match(&text) {
        return Some("It ran past the workflow's time limit".into());
    }
    // Which test failed is certain, whatever else was printed.
    let tests = preflight::failed_tests(&text);
    let n = failed_count(summary).max(tests.len());
    match (n, tests.first()) {
        (0, _) => {}
        (1, Some(name)) if name.chars().count() <= 48 => {
            return Some(format!("1 test failed: {name}"))
        }
        _ => return None,
    }
    // The rest is about how it ended: something a script tried early on and
    // got past isn't why it failed.
    let end = &lines[lines.len().saturating_sub(40)..];
    let has = |words: &[&str]| {
        end.iter().any(|l| {
            let l = l.to_ascii_lowercase();
            words.iter().any(|w| l.contains(w))
        })
    };
    if has(&["no space left on device", "disk quota exceeded"]) {
        return Some("The disk is full".into());
    }
    // Before missing packages: without a connection nothing is found.
    if has(&[
        "could not resolve host",
        "temporary failure in name resolution",
        "temporary failure resolving",
        "network is unreachable",
        "dns error: failed to lookup address",
    ]) {
        return Some("A download failed: no connection".into());
    }
    let packages = missing_packages(end);
    if !packages.is_empty() {
        let shown = packages[..packages.len().min(3)].join(", ");
        let more = match packages.len().saturating_sub(3) {
            0 => String::new(),
            k => format!(" and {k} more"),
        };
        return Some(match packages.len() {
            1 => format!("A package is missing: {shown}"),
            k => format!("{k} packages are missing: {shown}{more}"),
        });
    }
    if let Some(m) = last(end, crate::re!(r"No module named '?([\w.]+)'?")) {
        return Some(format!("Python can't find the module {m}"));
    }
    let near = &end[end.len().saturating_sub(12)..];
    let command = crate::re!(r"(?:^|: )([\w.+-]+): (?:command )?not found$");
    if let Some(c) = last(near, command) {
        return Some(format!("A command isn't installed: {c}"));
    }
    if end.iter().any(|l| {
        crate::re!(r"^Diff in .+:\d+:?$|^Would reformat: |^\d+ files? would be reformatted")
            .is_match(l)
    }) {
        return Some("The code needs formatting".into());
    }
    if has(&["implied by `-d warnings`", "`-d warnings` implied"]) {
        return Some("A compiler warning stopped it (they count as errors)".into());
    }
    let broken = crate::re!(r"error: could not compile `|error TS\d+: ");
    if end.iter().any(|l| broken.is_match(l)) {
        return Some("The code doesn't compile".into());
    }
    None
}

/// "2 failed, 41 passed" in a summary: how many tests that was.
pub fn failed_count(summary: &str) -> usize {
    crate::re!(r"(?:^|[ ,(])(\d+) (?:tests? )?failed\b")
        .captures_iter(summary)
        .filter_map(|c| c[1].parse().ok())
        .max()
        .unwrap_or(0)
}

/// How many problems a failure had: its failed tests, or its failed jobs
/// when it didn't get as far as tests. Never 0.
pub fn problems(summary: &str, output: &str) -> usize {
    let text = crate::logbook::messages(output).join("\n");
    failed_count(summary)
        .max(preflight::failed_tests(&text).len())
        .max(preflight::failed_jobs(output).len())
        .max(1)
}

/// Each job and how it went, from a summary's " · jobs: test failed, lint
/// passed": (its name, "failed").
pub fn jobs_in(summary: &str) -> Vec<(String, String)> {
    let Some(rest) = summary.split(" · jobs: ").nth(1) else {
        return Vec::new();
    };
    let line = rest.split(" · ").next().unwrap_or("");
    crate::re!(
        r"(.+?) (failed|passed(?:, \d+ steps? couldn't run here)?|not re-checked|couldn't run here)(?:, |$)"
    )
    .captures_iter(line)
    .map(|c| (c[1].to_string(), c[2].to_string()))
    .collect()
}

/// A summary without its jobs (shown on a line of their own).
pub fn without_jobs(summary: &str) -> String {
    summary
        .split(" · ")
        .filter(|p| !p.starts_with("jobs: "))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn last(lines: &[String], re: &regex::Regex) -> Option<String> {
    lines
        .iter()
        .rev()
        .find_map(|l| re.captures(l.trim_end()).map(|c| c[1].to_string()))
}

/// The packages makepkg, pacman, apt, dnf or pkg-config said they can't
/// find, by name.
fn missing_packages(lines: &[String]) -> Vec<String> {
    let one = [
        crate::re!(r"error: target not found: (\S+)"),
        crate::re!(r"E: Unable to locate package (\S+)"),
        crate::re!(r"E: Package '(\S+)' has no installation candidate"),
        crate::re!(r"No match for argument: (\S+)"),
        crate::re!(r"Package '?([\w.+-]+)'?,? (?:was )?not found in the pkg-config search path"),
        crate::re!(r"Package '([\w.+-]+)', required by '[^']+', not found"),
    ];
    let mut out: Vec<String> = Vec::new();
    let mut add = |n: &str| {
        // "other>=2" is the package "other".
        let n = n.split(['<', '>', '=']).next().unwrap_or(n);
        if !n.is_empty() && !out.iter().any(|o| o == n) {
            out.push(n.to_string());
        }
    };
    let mut names = false;
    for l in lines {
        let t = l.trim();
        if let (true, Some(n)) = (names, t.strip_prefix("-> ")) {
            add(n);
            continue;
        }
        names = t.ends_with("Missing dependencies:");
        for re in &one {
            if let Some(c) = re.captures(t) {
                add(&c[1]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gh(lines: &[&str]) -> String {
        lines
            .iter()
            .map(|m| format!("Arch\tBuild it\t2026-12-29T19:08:05.8181329Z {m}\n"))
            .collect()
    }

    #[test]
    fn says_why_when_the_output_does() {
        let of = |out: &str| of("", out, 1).unwrap_or_default();
        for (out, want) in [
            (
                gh(&[
                    "==> Missing dependencies:",
                    "  -> gcc-libs",
                    "==> Checking buildtime dependencies...",
                    "==> ERROR: Could not resolve all dependencies.",
                    "##[error]Process completed with exit code 8.",
                ]),
                "A package is missing: gcc-libs",
            ),
            (
                "E: Unable to locate package libfoo-dev\nE: Unable to locate package libbar\n"
                    .into(),
                "2 packages are missing: libfoo-dev, libbar",
            ),
            (
                "Temporary failure resolving 'archive.ubuntu.com'\nE: Unable to locate package x"
                    .into(),
                "A download failed: no connection",
            ),
            (
                gh(&["test a::draws ... FAILED", "test result: FAILED. 3 passed; 1 failed; 0 ignored"]),
                "1 test failed: draws",
            ),
            (
                "ModuleNotFoundError: No module named 'PySide6.QtCore'".into(),
                "Python can't find the module PySide6.QtCore",
            ),
            (
                "scripts/check.sh: line 4: shellcheck: command not found".into(),
                "A command isn't installed: shellcheck",
            ),
            ("sh: 1: ninja: not found".into(), "A command isn't installed: ninja"),
            ("Diff in /w/src/main.rs:12:\n-  a\n+ a".into(), "The code needs formatting"),
            (
                "error[E0308]: mismatched types\nerror: could not compile `app` (bin \"app\") due to 1 previous error".into(),
                "The code doesn't compile",
            ),
            (
                gh(&["##[error]The job has exceeded the maximum execution time of 30m0s"]),
                "It ran past the workflow's time limit",
            ),
        ] {
            assert_eq!(of(&out), want, "{out}");
        }
    }

    #[test]
    fn doesnt_guess() {
        // Nothing clear, several jobs or several tests: no reason given.
        assert_eq!(of("", "make: *** [Makefile:3: all] Error 1", 1), None);
        assert_eq!(of("", "E: Unable to locate package x", 2), None);
        assert_eq!(of("GitHub step failed · 2 failed, 4 passed", "", 1), None);
        // A command a script looked for and got past, long before the end.
        let mut out = "x.sh: line 1: tput: command not found\n".to_string();
        out.push_str(&"working\n".repeat(30));
        out.push_str("Error 1\n");
        assert_eq!(of("", &out, 1), None);
        // A test's own name about packages isn't a missing package.
        let t = "test says_unable_to_locate_package ... ok\nboom";
        assert_eq!(of("", t, 1), None);
    }

    #[test]
    fn counts_problems_and_jobs() {
        assert_eq!(problems("x · 3 failed, 41 passed", ""), 3);
        assert_eq!(problems("", "Failed: [a] X\nFailed: [b] Y\n"), 2);
        assert_eq!(problems("something", ""), 1);
        let s = "GitHub step \"T\" failed · 2 failed, 41 passed · jobs: test failed, Debian 13 passed, 1 step couldn't run here, lint passed, arch couldn't run here · fonts";
        let jobs = jobs_in(s);
        let got: Vec<(&str, &str)> = jobs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(
            got,
            [
                ("test", "failed"),
                ("Debian 13", "passed, 1 step couldn't run here"),
                ("lint", "passed"),
                ("arch", "couldn't run here")
            ]
        );
        assert!(!without_jobs(s).contains("jobs:"));
        assert!(without_jobs(s).ends_with("41 passed · fonts"));
        assert!(jobs_in("1 test failed").is_empty());
    }
}
