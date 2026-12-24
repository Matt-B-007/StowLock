// SPDX-License-Identifier: GPL-3.0-or-later
//! Running a project's GitHub workflow here, job by job (and in a
//! container, or with act).

use super::*;

/// Run the checks for a stack. Steps stop at the first failure.
/// A GitHub step that failed here (the check goes on with the other jobs).
pub(super) struct StepFailure {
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
pub(super) fn run_in_container(
    dir: &Path,
    image: &str,
    script: &str,
    job_env: &[(String, String)],
    env: &TestEnv,
    label: &str,
    secs: u64,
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
    let o = proc::run("podman", &a, &opts(secs));
    env.log.command_as("tests", label, &o);
    o
}

pub(super) fn run_plan(dir: &Path, plan: &crate::workflows::Plan, env: &TestEnv) -> TestResult {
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
        // The workflow's own limit when it sets one (as GitHub keeps to it);
        // otherwise StowLock's (Settings › Checks › Advanced › Test time limit).
        // A container job runs whole, in one go: an hour at least, unless
        // its workflow says otherwise.
        let mut timeout = match (step.timeout_mins, &step.container) {
            (Some(m), _) => m * 60,
            (None, Some(_)) => env.timeout_secs.max(3600),
            (None, None) => env.timeout_secs,
        };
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
            Some(image) => run_in_container(dir, image, &step.run, &step.env, env, &label, timeout),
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
        // Stopped at the workflow's own limit (not raised for installs):
        // GitHub would stop it there too, so that's a real failure.
        let own_limit = step.timeout_mins.filter(|m| m * 60 == timeout);
        let what = if let (true, Some(m)) = (o.timed_out, own_limit) {
            ran_past_workflow_limit(m)
        } else if o.timed_out {
            ran_out_of_time(timeout)
        } else {
            "failed".to_string()
        };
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
        let hint = if let (true, Some(m)) = (o.timed_out, own_limit) {
            Some(workflow_limit_hint(m))
        } else if o.timed_out {
            Some(time_limit_hint(timeout))
        } else if blocked {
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
        let note = if o.timed_out && own_limit.is_none() {
            format!(" · {TIME_LIMIT}")
        } else if blocked {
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
            what,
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
pub(super) fn run_with_act(dir: &Path, env: &TestEnv) -> Option<TestResult> {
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
