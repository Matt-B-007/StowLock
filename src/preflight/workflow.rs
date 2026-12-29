// SPDX-License-Identifier: GPL-3.0-or-later
//! Running a GitHub job in its container (podman), or the whole workflow
//! with act. The jobs that run here step by step are in plan.rs.

use super::*;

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
