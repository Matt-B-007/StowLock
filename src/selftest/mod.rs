// SPDX-License-Identifier: GPL-3.0-or-later
//! The self-test: proves each feature works, in a sandbox under the cache
//! folder, against a fake GitHub. Never touches the real workspace and never
//! writes to GitHub. Produces a report with an AI fix prompt per failure.

use crate::config::{AppPaths, APP_VERSION};
use crate::fixtures::Sandbox;
use crate::health::{Health, HealthState};
use crate::report;
use crate::util;
use std::path::Path;
use std::time::{Duration, Instant};

mod checks;
use checks::{fail, Bench, Check, CHECKS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail,
    Skip,
}

#[derive(Debug, Clone)]
pub struct CheckResult {
    pub id: &'static str,
    pub area: &'static str,
    pub name: &'static str,
    pub module: &'static str,
    pub outcome: Outcome,
    pub millis: u128,
    /// Skip reason, or failure "expected … / actual …".
    pub detail: String,
    pub expected: String,
    pub actual: String,
    pub next_step: String,
}

#[derive(Debug, Clone, Default)]
pub struct SelfTestReport {
    pub checks: Vec<CheckResult>,
    pub env: Vec<(String, String)>,
    pub kernel: String,
}

impl SelfTestReport {
    pub fn counts(&self) -> (usize, usize, usize) {
        let c = |o| self.checks.iter().filter(|r| r.outcome == o).count();
        (c(Outcome::Pass), c(Outcome::Fail), c(Outcome::Skip))
    }

    pub fn summary_line(&self) -> String {
        let (p, f, s) = self.counts();
        format!("{p} passed · {f} failed · {s} skipped")
    }

    /// Each skipped check with its own reason ("T19 Run/Editor: no
    /// terminal app found"), for Health and bug reports.
    pub fn skipped_lines(&self) -> Vec<String> {
        self.checks
            .iter()
            .filter(|c| c.outcome == Outcome::Skip)
            .map(|c| format!("{} {}: {}", c.id, c.area, c.detail))
            .collect()
    }

    /// The summary, then one line per skipped check.
    pub fn summary_with_skips(&self) -> String {
        let mut s = self.summary_line();
        for l in self.skipped_lines() {
            s.push_str("\n- Skipped ");
            s.push_str(&l);
        }
        s
    }

    pub fn ai_prompts(&self) -> String {
        let mut s = String::new();
        for c in self.checks.iter().filter(|c| c.outcome == Outcome::Fail) {
            s.push_str(&format!(
                "StowLock {APP_VERSION} self-test {} ({}) failed. Expected: {} Actual: {} Module: {}. Fix the cause without changing behaviour elsewhere, and add a regression test.\n",
                c.id, c.area, c.expected, c.actual, c.module
            ));
        }
        s
    }

    pub fn to_markdown(&self) -> String {
        let mut s = format!(
            "# StowLock self-test\n\n**{}**  \nStowLock {APP_VERSION} · {}\n\n",
            self.summary_line(),
            util::now_iso()
        );
        s.push_str("## Summary\n\n| ID | Area | Check | Result | Time |\n| --- | --- | --- | --- | --- |\n");
        for c in &self.checks {
            let r = match c.outcome {
                Outcome::Pass => "PASS",
                Outcome::Fail => "FAIL",
                Outcome::Skip => "SKIP",
            };
            s.push_str(&format!(
                "| {} | {} | {} | {r} | {} ms |\n",
                c.id, c.area, c.name, c.millis
            ));
        }
        let fails: Vec<&CheckResult> = self
            .checks
            .iter()
            .filter(|c| c.outcome == Outcome::Fail)
            .collect();
        if !fails.is_empty() {
            s.push_str("\n## Needs fixing\n\n");
            for c in &fails {
                s.push_str(&format!(
                    "### {} {}: {}\n\n- **Expected:** {}\n- **Actual:** {}\n- **Module:** `{}`\n- **Next step:** {}\n\n",
                    c.id, c.area, c.name, c.expected, c.actual, c.module, c.next_step
                ));
            }
        }
        let skips: Vec<&CheckResult> = self
            .checks
            .iter()
            .filter(|c| c.outcome == Outcome::Skip)
            .collect();
        if !skips.is_empty() {
            s.push_str("\n## Skipped\n\n");
            for c in skips {
                s.push_str(&format!("- {} {}: {}\n", c.id, c.name, c.detail));
            }
        }
        s.push_str(&format!(
            "\n## Environment\n\n- **StowLock:** {APP_VERSION}\n- **Kernel:** {}\n",
            self.kernel
        ));
        for (t, v) in &self.env {
            s.push_str(&format!("- **{t}:** {v}\n"));
        }
        if !fails.is_empty() {
            s.push_str(&format!(
                "\n## AI fix prompt\n\n```text\n{}```\n",
                self.ai_prompts()
            ));
        }
        s
    }

    /// Feed results into the Health view.
    pub fn apply_to_health(&self, paths: &AppPaths) {
        let mut h = HealthState::load(paths);
        let mut by_area: std::collections::BTreeMap<&str, Vec<&CheckResult>> = Default::default();
        for c in &self.checks {
            by_area.entry(c.area).or_default().push(c);
        }
        for (area, cs) in by_area {
            let status = if cs.iter().any(|c| c.outcome == Outcome::Fail) {
                Health::Broken
            } else if cs.iter().all(|c| c.outcome == Outcome::Skip) {
                // Not tried isn't a problem: leave what real use last said.
                let before = h.get(area);
                if before.status == Health::NotUsed {
                    continue;
                }
                before.status
            } else {
                Health::Working
            };
            let hint = cs
                .iter()
                .find(|c| c.outcome != Outcome::Pass)
                .map(|c| {
                    if c.outcome == Outcome::Fail {
                        c.next_step.clone()
                    } else {
                        c.detail.clone()
                    }
                })
                .unwrap_or_default();
            h.set(area, status, "self-test", &hint);
        }
        let _ = h.save(paths);
    }
}

/// Run one check. A crash is a failure too, not the end of the self-test.
fn run_one(check: &Check, bench: &Bench) -> CheckResult {
    let t = Instant::now();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (check.run)(bench)))
        .unwrap_or_else(|p| {
            let msg = p
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "panic".into());
            Err(fail("no crash", format!("crashed: {msg}")))
        });
    let (outcome, detail, expected, actual) = match r {
        Ok(None) => (Outcome::Pass, String::new(), String::new(), String::new()),
        Ok(Some(reason)) => (Outcome::Skip, reason, String::new(), String::new()),
        Err(f) => (
            Outcome::Fail,
            format!("expected {} / actual {}", f.expected, f.actual),
            f.expected,
            f.actual,
        ),
    };
    CheckResult {
        id: check.id,
        area: check.area,
        name: check.name,
        module: check.module,
        outcome,
        millis: t.elapsed().as_millis(),
        detail,
        expected,
        actual,
        next_step: check.next_step.to_string(),
    }
}

/// Folders of self-tests that never finished (StowLock was closed, or the
/// computer shut down): gone once they're a day old.
fn remove_leftovers(cache: &Path) {
    let day = Duration::from_secs(24 * 3600);
    for e in std::fs::read_dir(cache).into_iter().flatten().flatten() {
        let ours = e.file_name().to_string_lossy().starts_with("selftest-");
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|a| a > day));
        if ours && old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Run every check. `online` adds read-only GitHub checks.
pub fn run(real: &AppPaths, online: bool) -> SelfTestReport {
    let root = real
        .cache_dir
        .join(format!("selftest-{}", util::now_stamp_secs()));
    let _ = util::ensure_private_dir(&real.cache_dir);
    remove_leftovers(&real.cache_dir);
    let sb = match Sandbox::new(&root) {
        Ok(s) => s,
        Err(e) => {
            return SelfTestReport {
                checks: vec![CheckResult {
                    id: "T00",
                    area: "Settings & state",
                    name: "Create sandbox",
                    module: "selftest/mod.rs",
                    outcome: Outcome::Fail,
                    millis: 0,
                    detail: e.clone(),
                    expected: "a sandbox folder".into(),
                    actual: e,
                    next_step: "Check that the cache folder is writable.".into(),
                }],
                ..Default::default()
            };
        }
    };
    let tmp = root.join("scratch");
    let _ = std::fs::create_dir_all(&tmp);
    let bench = Bench { sb, tmp, online };
    let checks = CHECKS.iter().map(|c| run_one(c, &bench)).collect();
    let env = report::collect_env(None, None);
    let _ = std::fs::remove_dir_all(&root);
    SelfTestReport {
        checks,
        env: env.tools,
        kernel: env.kernel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_self_tests_are_cleaned_up() {
        let d = tempfile::tempdir().unwrap();
        for n in ["selftest-old", "selftest-new", "builds"] {
            std::fs::create_dir_all(d.path().join(n).join("x")).unwrap();
            if n != "selftest-new" {
                let two_days_ago = std::time::SystemTime::now() - Duration::from_secs(48 * 3600);
                let f = std::fs::File::open(d.path().join(n)).unwrap();
                f.set_modified(two_days_ago).unwrap();
            }
        }
        remove_leftovers(d.path());
        assert!(!d.path().join("selftest-old").exists());
        assert!(d.path().join("selftest-new").exists(), "may be running now");
        assert!(d.path().join("builds").exists(), "not the self-test's");
    }

    /// A check that fails, or even crashes, is one failed line: the rest
    /// still run.
    #[test]
    fn a_crashing_check_is_a_failure() {
        let d = tempfile::tempdir().unwrap();
        let bench = Bench {
            sb: Sandbox::new(&d.path().join("sb")).unwrap(),
            tmp: d.path().to_path_buf(),
            online: false,
        };
        let one = |run| {
            let check = Check {
                id: "T99",
                area: "Tests",
                name: "x",
                module: "x.rs",
                next_step: "look",
                run,
            };
            run_one(&check, &bench)
        };
        let crash = one(|_| panic!("boom"));
        assert_eq!(crash.outcome, Outcome::Fail);
        assert_eq!(crash.actual, "crashed: boom");
        assert_eq!(one(|_| Err(fail("a", "b"))).detail, "expected a / actual b");
        assert_eq!(one(|_| Ok(Some("why".into()))).outcome, Outcome::Skip);
        assert_eq!(one(|_| Ok(None)).outcome, Outcome::Pass);
    }

    #[test]
    fn a_skipped_check_isnt_a_problem() {
        let d = tempfile::tempdir().unwrap();
        let paths = AppPaths::under(d.path());
        paths.ensure().unwrap();
        let skip = |area: &'static str| CheckResult {
            id: "T01",
            area,
            name: "Sign-in",
            module: "auth.rs",
            outcome: Outcome::Skip,
            millis: 0,
            detail: "not signed in to GitHub yet, so sign-in couldn't be checked".into(),
            expected: String::new(),
            actual: String::new(),
            next_step: String::new(),
        };
        HealthState::record(&paths, "Tools & sign-in", true, "");
        let r = SelfTestReport {
            checks: vec![skip("Tools & sign-in"), skip("Run/Editor")],
            ..Default::default()
        };
        r.apply_to_health(&paths);
        let h = HealthState::load(&paths);
        assert_eq!(h.get("Tools & sign-in").status, Health::Working);
        assert_eq!(h.get("Run/Editor").status, Health::NotUsed);
        // The reason is named, not a general "isn't set up".
        assert_eq!(r.summary_line(), "0 passed · 0 failed · 2 skipped");
        assert!(r
            .summary_with_skips()
            .contains("Skipped T01 Tools & sign-in: not signed in"));
    }

    #[test]
    fn self_test_passes_here() {
        let d = tempfile::tempdir().unwrap();
        let paths = AppPaths::under(d.path());
        paths.ensure().unwrap();
        let r = run(&paths, false);
        let fails: Vec<String> = r
            .checks
            .iter()
            .filter(|c| c.outcome == Outcome::Fail)
            .map(|c| format!("{} {}: {}", c.id, c.name, c.detail))
            .collect();
        assert!(fails.is_empty(), "{fails:#?}");
        assert_eq!(r.checks.len(), 23);
        let md = r.to_markdown();
        assert!(md.contains("## Summary") && md.contains("## Environment"));
        r.apply_to_health(&paths);
        assert!(HealthState::load(&paths).get("Extraction").status == Health::Working);
        assert!(
            !d.path().join("cache").read_dir().unwrap().any(|e| e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("selftest-")),
            "sandbox removed"
        );
    }
}
