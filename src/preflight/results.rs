// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading what a check printed: the counts, the failed tests and jobs,
//! and whether a failure is the project's or this machine's.

use super::*;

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

/// Does the failure look like text or layout that depends on the font?
pub(super) fn font_related(output: &str) -> bool {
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
pub(super) fn counts_line(p: u64, f: u64, skipped: u64) -> String {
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
pub(super) fn more_totals(t: &str) -> Option<String> {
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
pub(super) fn pytest_totals(transcript: &str) -> Option<String> {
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

pub(super) fn machine_specific(output: &str, dir: &Path, env: &TestEnv) -> bool {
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
pub(super) fn some_failed(text: &str) -> bool {
    crate::re!(r"(\d+) failed")
        .captures_iter(text)
        .any(|c| c[1].parse::<u64>().unwrap_or(0) > 0)
}

/// Did any tests pass? ("1154 passed", "75 passed, 0 failed")
pub(super) fn some_passed(counts: &str) -> bool {
    crate::re!(r"(\d+) passed")
        .captures_iter(counts)
        .any(|c| c[1].parse::<u64>().unwrap_or(0) > 0)
}

/// Something really failed: failed tests, a panic, a compile error, a
/// formatting diff. Then a missing tool later on isn't the whole story.
pub(super) fn real_failure(block: &str) -> bool {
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
