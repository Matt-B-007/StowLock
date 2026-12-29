// SPDX-License-Identifier: GPL-3.0-or-later
//! The built-in checks for a language, when there's no workflow to run.

use super::*;

pub(super) fn run_lang(dir: &Path, stack: Stack, env: &TestEnv) -> TestResult {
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
        .and_then(|_| crate::langs::copy_for_checks(dir, &work, stack));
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
            let what = if o.timed_out {
                format!("{} · {TIME_LIMIT}", ran_out_of_time(env.timeout_secs))
            } else {
                "failed".to_string()
            };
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
pub(super) fn junit_line(work: &Path, dirs: &[PathBuf]) -> Option<String> {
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
