// SPDX-License-Identifier: GPL-3.0-or-later
//! The self-test's checks: a table of them, in order, then a function for
//! each. T11 to T16 share one project on a fake GitHub, so each goes on from
//! the one before.

use super::*;
use crate::cleanup;
use crate::config::Config;
use crate::detect::{self, Stack};
use crate::extract::{self, Limits};
use crate::fixtures::{fake_token, Sandbox};
use crate::git;
use crate::history::History;
use crate::install::InstallPaths;
use crate::instance;
use crate::pipeline::{self, Mode, PushRequest, StageRequest};
use crate::proc::{self, Opts};
use crate::report::{self, RedactContext};
use crate::secrets;
use crate::uninstall;
use crate::updater;
use crate::version::{self, Channel};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// What a check has to work with.
pub(super) struct Bench {
    pub sb: Sandbox,
    /// A scratch folder in the sandbox.
    pub tmp: PathBuf,
    /// Asked to check the GitHub sign-in as well (read-only).
    pub online: bool,
}

impl Bench {
    /// Staging the shared project from a zip.
    fn req(&self, zip: &Path, mode: Mode) -> StageRequest {
        StageRequest {
            zip: zip.to_path_buf(),
            slug: "selftest-app".into(),
            owner: self.sb.owner.clone(),
            mode,
            replace_local: false,
            description: "Self-test".into(),
            license: "MIT".into(),
            license_holder: "Self-Test".into(),
        }
    }

    /// Pushing the shared project.
    fn preq(&self, mode: Mode, tag: &str, channel: Channel, zip: Option<PathBuf>) -> PushRequest {
        PushRequest {
            slug: "selftest-app".into(),
            owner: self.sb.owner.clone(),
            mode,
            private: true,
            description: "Self-test".into(),
            topics: vec![],
            tag: tag.into(),
            channel,
            commit_message: version::default_commit_message(mode == Mode::New, tag),
            archive_zip: zip,
            archive_move: true,
        }
    }
}

/// None: passed. Some: skipped, and why.
pub(super) type Checked = Result<Option<String>, Fail>;

/// One check: what it's called, where to look when it fails, and how it's
/// done.
pub(super) struct Check {
    pub id: &'static str,
    /// The part of StowLock it's about (as on Health).
    pub area: &'static str,
    pub name: &'static str,
    /// The code it's about, for the AI fix prompt.
    pub module: &'static str,
    /// What to do when it fails.
    pub next_step: &'static str,
    pub run: fn(&Bench) -> Checked,
}

pub(super) const CHECKS: &[Check] = &[
    Check {
        id: "T01",
        area: "Tools & sign-in",
        name: "git and gh present; signed in; credential helper set",
        module: "auth.rs",
        next_step: "Install git and gh from Settings → GitHub account, then sign in.",
        run: sign_in,
    },
    Check {
        id: "T02",
        area: "Zip intake",
        name: "Slug rules, name formatting and version detection",
        module: "detect.rs",
        next_step: "Fix slug_from_filename suffix patterns.",
        run: zip_names,
    },
    Check {
        id: "T03",
        area: "Extraction",
        name: "Rejects ../ paths, absolute paths and symlinks",
        module: "extract.rs",
        next_step: "Make sure every entry uses enclosed_name() and symlinks are skipped.",
        run: unsafe_zips,
    },
    Check {
        id: "T04",
        area: "Extraction",
        name: "Zip bomb guard",
        module: "extract.rs",
        next_step: "Enforce the byte and entry limits while writing.",
        run: zip_bomb,
    },
    Check {
        id: "T05",
        area: "Extraction",
        name: "Unwraps one top folder only; keeps executable bits",
        module: "extract.rs",
        next_step: "Check unwrap_single_folder and the permission logic.",
        run: unwrapping,
    },
    Check {
        id: "T06",
        area: "Clean-up",
        name: "Removes junk and node_modules; keeps .env; .gitignore gets .env once",
        module: "cleanup.rs",
        next_step: "Check JUNK_DIRS and add_env_rules.",
        run: clean_up,
    },
    Check {
        id: "T07",
        area: "Stack detection",
        name: "Every kind of project StowLock checks",
        module: "detect.rs",
        next_step: "Check detect_stack marker files.",
        run: stacks,
    },
    Check {
        id: "T08",
        area: "Clean-up",
        name: "File over 100 MB blocks push",
        module: "cleanup.rs",
        next_step: "Check size_check thresholds.",
        run: huge_files,
    },
    Check {
        id: "T09",
        area: "Secret scan",
        name: "Finds a planted fake key, masks it, ignores .env.example",
        module: "secrets.rs",
        next_step: "Check PATTERNS and masking.",
        run: secret_scan,
    },
    Check {
        id: "T10",
        area: "Tests",
        name: "Passing project passes, failing project fails",
        module: "preflight/mod.rs",
        next_step: "Check run_tests for Python.",
        run: project_tests,
    },
    Check {
        id: "T11",
        area: "New repo push",
        name: "Init, commit and push to the fake remote; one commit on main",
        module: "pipeline.rs",
        next_step: "Check stage_new and push (Mode::New).",
        run: new_repo,
    },
    Check {
        id: "T12",
        area: "Update sync",
        name: "Removed file disappears; .git kept; changes summary correct",
        module: "pipeline.rs",
        next_step: "Check stage_update's sync step.",
        run: update,
    },
    Check {
        id: "T13",
        area: "Update sync",
        name: "Refuses a dirty tree and diverged history; never force-pushes",
        module: "pipeline.rs",
        next_step: "Check the status and pull --ff-only guards.",
        run: refusals,
    },
    Check {
        id: "T14",
        area: "Tags & releases",
        name: "Stable, beta and release candidate suggestions; beta marked pre-release",
        module: "version.rs",
        next_step: "Check suggest() and create_release prerelease flag.",
        run: releases,
    },
    Check {
        id: "T15",
        area: "Archive",
        name: "Correct name; never overwrites; Archive Only pushes nothing",
        module: "archive.rs",
        next_step: "Check archive_name and archive_only.",
        run: archiving,
    },
    Check {
        id: "T16",
        area: "History",
        name: "Pushes recorded; Pushed today count correct",
        module: "history.rs",
        next_step: "Check History::append in push().",
        run: history,
    },
    Check {
        id: "T17",
        area: "Settings & state",
        name: "Corrupt JSON recovered; atomic private writes",
        module: "util.rs",
        next_step: "Check read_json_or_default and atomic_write.",
        run: state_files,
    },
    Check {
        id: "T18",
        area: "Bug report",
        name: "Redaction removes tokens, secrets and home path",
        module: "report.rs",
        next_step: "Check report::redact rules.",
        run: redaction,
    },
    Check {
        id: "T19",
        area: "Run/Editor",
        name: "A terminal launcher is found",
        module: "pipeline.rs",
        next_step: "Install konsole or another terminal.",
        run: terminal,
    },
    Check {
        id: "T20",
        area: "Self-update",
        name: "Update channels; version comparison; checksum mismatch and bad signatures rejected",
        module: "updater.rs / signing.rs",
        next_step: "Check is_newer, verify_download and the built-in signing keys.",
        run: updates,
    },
    Check {
        id: "T21",
        area: "Uninstall",
        name: "Each level lists exactly its paths; Everything is guarded",
        module: "uninstall.rs",
        next_step: "Check plan() and workspace_refusals().",
        run: uninstalling,
    },
    Check {
        id: "T22",
        area: "Settings & state",
        name: "Single-instance lock and pending hand-off",
        module: "instance.rs",
        next_step: "Check acquire() and take_pending().",
        run: one_copy,
    },
    Check {
        id: "T23",
        area: "Settings & state",
        name: "Privacy: no token in logs or reports; private files; clean Run environment",
        module: "report.rs / proc.rs",
        next_step: "Check write-time redaction, file modes and env scrubbing.",
        run: privacy,
    },
];

/// A failed expectation.
pub(super) struct Fail {
    pub expected: String,
    pub actual: String,
}

pub(super) fn fail(expected: impl Into<String>, actual: impl Into<String>) -> Fail {
    Fail {
        expected: expected.into(),
        actual: actual.into(),
    }
}

macro_rules! ensure {
    ($cond:expr, $exp:expr, $act:expr) => {
        if !$cond {
            return Err(fail($exp, $act));
        }
    };
}

/// Does gh's error say the network failed (rather than the sign-in)?
fn offline_error(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    [
        "dial tcp",
        "no such host",
        "could not resolve",
        "timeout",
        "timed out",
        "connection refused",
        "network is unreachable",
        "error connecting",
    ]
    .iter()
    .any(|w| t.contains(w))
}

fn mode_of(p: &Path) -> u32 {
    std::fs::metadata(p)
        .map(|m| m.permissions().mode() & 0o777)
        .unwrap_or(0)
}

/// T01 Tools & sign-in: git and gh present; signed in; credential helper set.
fn sign_in(bench: &Bench) -> Checked {
    ensure!(
        proc::which("git").is_some(),
        "git installed",
        "git not found"
    );
    ensure!(proc::which("gh").is_some(), "gh installed", "gh not found");
    // Signed in? Then the read-only checks run without being asked.
    let token = proc::run(
        "gh",
        &["auth", "token", "--hostname", "github.com"],
        &Opts::default_timeout(),
    );
    if !bench.online && !token.ok() {
        return Ok(Some(
            "not signed in to GitHub yet, so sign-in couldn't be checked".into(),
        ));
    }
    // A token handed in by the environment (a CI machine, a script)
    // isn't your StowLock sign-in: only checked when asked to.
    let from_env = ["GH_TOKEN", "GITHUB_TOKEN"]
        .iter()
        .any(|v| std::env::var_os(v).is_some_and(|t| !t.is_empty()));
    if !bench.online && from_env {
        return Ok(Some(
            "the GitHub token comes from GH_TOKEN, not a sign-in, so it wasn't checked".into(),
        ));
    }
    let st = proc::run(
        "gh",
        &["auth", "status", "--hostname", "github.com"],
        &Opts::default_timeout(),
    );
    if !st.ok() && offline_error(&st.combined()) {
        return Ok(Some(
            "GitHub couldn't be reached (offline?), so sign-in couldn't be checked".into(),
        ));
    }
    ensure!(st.ok(), "signed in to GitHub", "gh auth status failed");
    let helper = proc::run(
        "git",
        &["config", "--global", "--get-regexp", "credential.*helper"],
        &Opts::default_timeout(),
    );
    ensure!(
        helper.stdout.contains("gh"),
        "git credential helper uses gh",
        "no gh credential helper (run gh auth setup-git)"
    );
    let one = proc::run(
        "gh",
        &["repo", "list", "--limit", "1"],
        &Opts::default_timeout(),
    );
    ensure!(one.ok(), "repo list readable", "gh repo list failed");
    Ok(None)
}

/// T02 Zip intake: Slug rules, name formatting and version detection.
fn zip_names(bench: &Bench) -> Checked {
    for (input, want) in [
        ("sluice-v2.zip", "sluice"),
        ("My App (1).zip", "my-app"),
        ("tool-2026-11-22.zip", "tool"),
        ("sluice-main.zip", "sluice"),
        ("x-v0.2.0-beta.1.zip", "x"),
    ] {
        let got = detect::slug_from_filename(input);
        ensure!(
            got == want,
            format!("{input} → {want}"),
            format!("{input} → {got}")
        );
    }
    let typed = detect::format_typing("My Cool App");
    ensure!(
        typed == "my-cool-app",
        "\"My Cool App\" → my-cool-app",
        typed
    );
    ensure!(
        detect::valid_slug("Sluice"),
        "existing name \"Sluice\" accepted",
        "rejected"
    );
    let zp = bench.tmp.join("sluice-v0.11.7.zip");
    extract::write_zip(&zp, &[("a.txt", b"a", 0o644)]).map_err(|e| fail("zip", e))?;
    let v = detect::detect_version(&zp, "v")
        .map(|v| v.tag)
        .unwrap_or_default();
    ensure!(v == "v0.11.7", "version v0.11.7 read from the zip name", v);
    Ok(None)
}

/// T03 Extraction: Rejects ../ paths, absolute paths and symlinks.
fn unsafe_zips(bench: &Bench) -> Checked {
    use std::io::Write;
    let zp = bench.tmp.join("evil.zip");
    let f = std::fs::File::create(&zp).map_err(|e| fail("zip created", e.to_string()))?;
    let mut z = zip::ZipWriter::new(f);
    let o = zip::write::SimpleFileOptions::default();
    for n in ["../evil.txt", "/abs-evil.txt"] {
        z.start_file(n, o)
            .map_err(|e| fail("zip entry", e.to_string()))?;
        z.write_all(b"x").ok();
    }
    z.add_symlink("link", "/etc/passwd", o)
        .map_err(|e| fail("zip symlink", e.to_string()))?;
    z.start_file("ok.txt", o).ok();
    z.write_all(b"ok").ok();
    z.finish().map_err(|e| fail("zip written", e.to_string()))?;
    let out = bench.tmp.join("evil-out");
    let r = extract::extract_zip(&zp, &out).map_err(|e| fail("extraction runs", e))?;
    ensure!(
        !bench.tmp.join("evil.txt").exists(),
        "nothing written outside",
        "../evil.txt escaped"
    );
    ensure!(
        !out.join("link").exists(),
        "symlink skipped",
        "symlink extracted"
    );
    ensure!(
        out.join("ok.txt").exists(),
        "safe file extracted",
        "ok.txt missing"
    );
    ensure!(
        !r.skipped_symlinks.is_empty(),
        "symlink reported",
        "not reported"
    );
    Ok(None)
}

/// T04 Extraction: Zip bomb guard.
fn zip_bomb(bench: &Bench) -> Checked {
    let zp = bench.tmp.join("bomb.zip");
    extract::write_zip(&zp, &[("big.txt", &vec![b'a'; 300_000], 0o644)])
        .map_err(|e| fail("zip", e))?;
    let r = extract::extract_zip_with(
        &zp,
        &bench.tmp.join("bomb-out"),
        &Limits {
            max_bytes: 100_000,
            max_entries: 100,
        },
    );
    ensure!(r.is_err(), "extraction refused", "extracted anyway");
    Ok(None)
}

/// T05 Extraction: Unwraps one top folder only; keeps executable bits.
fn unwrapping(bench: &Bench) -> Checked {
    let zp = bench.tmp.join("wrap.zip");
    extract::write_zip(
        &zp,
        &[
            ("app-main/a.txt", b"a", 0o644),
            ("app-main/tool", b"bin", 0o755),
            ("app-main/s.sh", b"#!/bin/sh\n", 0o644),
        ],
    )
    .map_err(|e| fail("zip", e))?;
    let out = bench.tmp.join("wrap-out");
    let r = extract::extract_zip(&zp, &out).map_err(|e| fail("extract", e))?;
    ensure!(
        r.unwrapped.as_deref() == Some("app-main"),
        "unwrapped app-main",
        format!("{:?}", r.unwrapped)
    );
    ensure!(
        mode_of(&out.join("tool")) & 0o111 != 0,
        "tool executable",
        "not executable"
    );
    ensure!(
        mode_of(&out.join("s.sh")) & 0o111 != 0,
        "shebang file executable",
        "not executable"
    );
    Ok(None)
}

/// T06 Clean-up: Removes junk and node_modules; keeps .env; .gitignore gets .env once.
fn clean_up(bench: &Bench) -> Checked {
    let d = bench.tmp.join("clean");
    std::fs::create_dir_all(d.join("node_modules/x")).ok();
    std::fs::write(d.join(".DS_Store"), "x").ok();
    std::fs::write(d.join(".env"), "S=1").ok();
    std::fs::write(d.join(".gitignore"), "dist/\n").ok();
    cleanup::cleanup(&d, Stack::Node).map_err(|e| fail("clean-up runs", e))?;
    cleanup::cleanup(&d, Stack::Node).map_err(|e| fail("clean-up runs twice", e))?;
    let gi = std::fs::read_to_string(d.join(".gitignore")).unwrap_or_default();
    ensure!(
        !d.join("node_modules").exists() && !d.join(".DS_Store").exists(),
        "junk removed",
        "junk still there"
    );
    ensure!(d.join(".env").exists(), ".env kept", ".env deleted");
    ensure!(
        gi.matches("\n.env\n").count() == 1,
        ".env rule once",
        format!("{} times", gi.matches("\n.env\n").count())
    );
    Ok(None)
}

/// T07 Stack detection: Every kind of project StowLock checks.
fn stacks(bench: &Bench) -> Checked {
    for (file, want) in [
        ("Cargo.toml", Stack::Rust),
        ("package.json", Stack::Node),
        ("main.py", Stack::Python),
        ("go.mod", Stack::Go),
        ("pom.xml", Stack::Java),
        ("CMakeLists.txt", Stack::Cpp),
        ("App.csproj", Stack::CSharp),
        ("Gemfile", Stack::Ruby),
        ("composer.json", Stack::Php),
        ("Package.swift", Stack::Swift),
        ("pubspec.yaml", Stack::Dart),
        ("mix.exs", Stack::Elixir),
        ("deno.json", Stack::Deno),
        ("bunfig.toml", Stack::Bun),
        ("index.html", Stack::Web),
        ("build.sh", Stack::Shell),
        ("notes.md", Stack::Other),
    ] {
        let d = bench.tmp.join(format!("stack-{file}"));
        std::fs::create_dir_all(&d).ok();
        std::fs::write(d.join(file), "x").ok();
        let got = detect::detect_stack(&d);
        ensure!(got == want, format!("{file} → {}", want.name()), got.name());
    }
    Ok(None)
}

/// T08 Clean-up: File over 100 MB blocks push.
fn huge_files(bench: &Bench) -> Checked {
    let d = bench.tmp.join("big");
    std::fs::create_dir_all(&d).ok();
    let f = std::fs::File::create(d.join("huge.bin")).map_err(|e| fail("file", e.to_string()))?;
    f.set_len(cleanup::BLOCK_BYTES + 1).ok();
    let (_, block) = cleanup::size_check(&d, &["huge.bin".into()]);
    ensure!(block.len() == 1, "blocked", "not blocked");
    Ok(None)
}

/// T09 Secret scan: Finds a planted fake key, masks it, ignores .env.example.
fn secret_scan(bench: &Bench) -> Checked {
    let d = bench.tmp.join("sec");
    std::fs::create_dir_all(&d).ok();
    let tok = fake_token();
    std::fs::write(d.join("cfg.js"), format!("k='{tok}'")).ok();
    std::fs::write(d.join(".env.example"), format!("K={tok}")).ok();
    let hits = secrets::scan_files(&d, &["cfg.js".into(), ".env.example".into()]);
    ensure!(hits.len() == 1, "1 hit", format!("{} hits", hits.len()));
    ensure!(
        !hits[0].masked.contains(&tok[4..]),
        "masked value",
        "full value shown"
    );
    Ok(None)
}

/// T10 Tests: Passing project passes, failing project fails.
fn project_tests(bench: &Bench) -> Checked {
    if proc::which("python3").is_none() {
        return Ok(Some("python3 not installed".into()));
    }
    let env = crate::preflight::TestEnv {
        build_cache: None,
        match_github: false,
        exact: false,
        clean_home: false,
        github_fonts: false,
        sandbox: false,
        offline: false,
        only_jobs: Vec::new(),
        containers: false,
        timeout_secs: 60,
        cancel: Default::default(),
        pass_env: false,
        log: &bench.sb.ctx.log,
    };
    let d = bench.tmp.join("py");
    std::fs::create_dir_all(&d).ok();
    std::fs::write(d.join("main.py"), "print(1)\n").ok();
    let ok = crate::preflight::run_tests(&d, Stack::Python, &env);
    ensure!(
        ok.status == crate::preflight::TestStatus::Passed,
        "passed",
        ok.summary
    );
    std::fs::write(d.join("bad.py"), "def x(:\n").ok();
    let bad = crate::preflight::run_tests(&d, Stack::Python, &env);
    ensure!(
        bad.status == crate::preflight::TestStatus::Failed,
        "failed",
        bad.summary
    );
    Ok(None)
}

/// T11 New repo push: Init, commit and push to the fake remote; one commit on main.
fn new_repo(bench: &Bench) -> Checked {
    let zip1 = bench.sb.python_zip(
        "selftest-app-main.zip",
        "selftest-app-main",
        &[("old.py", b"x = 1\n")],
    );
    pipeline::stage(&bench.sb.ctx, &bench.req(&zip1, Mode::New)).map_err(|e| fail("staged", e))?;
    pipeline::push(
        &bench.sb.ctx,
        &bench.preq(Mode::New, "v0.1.0", Channel::Stable, Some(zip1.clone())),
    )
    .map_err(|e| fail("pushed", e))?;
    let bare = bench.sb.fake.bare(&bench.sb.owner, "selftest-app");
    let n = git::git_bare(&bare, &["rev-list", "--count", "main"]).stdout_trim();
    ensure!(n == "1", "1 commit", format!("{n} commits"));
    Ok(None)
}

/// T12 Update sync: Removed file disappears; .git kept; changes summary correct.
fn update(bench: &Bench) -> Checked {
    let z = bench.sb.zip(
        "selftest-app-v2.zip",
        &[
            ("main.py", b"print(2)\n", 0o644),
            ("util.py", b"def add(a, b):\n    return a + b\n", 0o644),
            ("run.sh", b"#!/bin/sh\npython3 main.py\n", 0o755),
        ],
    );
    let st = pipeline::stage(&bench.sb.ctx, &bench.req(&z, Mode::Update))
        .map_err(|e| fail("staged update", e))?;
    let ch = st.changes.unwrap_or_default();
    ensure!(
        ch.removed.iter().any(|f| f == "old.py"),
        "old.py removed",
        ch.summary()
    );
    ensure!(
        bench.sb.ctx.workspace().join("selftest-app/.git").exists(),
        ".git kept",
        ".git gone"
    );
    pipeline::push(
        &bench.sb.ctx,
        &bench.preq(Mode::Update, "", Channel::Stable, None),
    )
    .map_err(|e| fail("pushed update", e))?;
    Ok(None)
}

/// T13 Update sync: Refuses a dirty tree and diverged history; never force-pushes.
fn refusals(bench: &Bench) -> Checked {
    let dir = bench.sb.ctx.workspace().join("selftest-app");
    let z = bench
        .sb
        .zip("selftest-app-v3.zip", &[("main.py", b"print(3)\n", 0o644)]);
    std::fs::write(dir.join("wip.txt"), "x").ok();
    let e = pipeline::stage(&bench.sb.ctx, &bench.req(&z, Mode::Update));
    ensure!(
        e.as_ref()
            .err()
            .map(|s| s.contains("unsaved"))
            .unwrap_or(false),
        "dirty tree refused",
        format!("{e:?}")
    );
    std::fs::remove_file(dir.join("wip.txt")).ok();
    let bare = bench.sb.fake.bare(&bench.sb.owner, "selftest-app");
    let other = bench.tmp.join("other");
    git::git(
        &bench.tmp,
        &[
            "clone",
            &bare.display().to_string(),
            &other.display().to_string(),
        ],
    );
    std::fs::write(other.join("r.txt"), "r").ok();
    git::git(&other, &["add", "-A"]);
    git::git(
        &other,
        &[
            "-c",
            "user.name=s",
            "-c",
            "user.email=s@x",
            "commit",
            "-m",
            "remote",
        ],
    );
    git::git(&other, &["push", "origin", "main"]);
    std::fs::write(dir.join("l.txt"), "l").ok();
    git::git(&dir, &["add", "-A"]);
    git::git(
        &dir,
        &[
            "-c",
            "user.name=s",
            "-c",
            "user.email=s@x",
            "commit",
            "-m",
            "local",
        ],
    );
    let e2 = pipeline::stage(&bench.sb.ctx, &bench.req(&z, Mode::Update));
    ensure!(e2.is_err(), "diverged history refused", "staged anyway");
    let head = git::git_bare(&bare, &["log", "-1", "--format=%s", "main"]).stdout_trim();
    ensure!(
        head == "remote",
        "remote untouched",
        format!("remote head is {head}")
    );
    git::git(&dir, &["reset", "--hard", "origin/main"]);
    git::git(&dir, &["pull", "--ff-only", "origin", "main"]);
    Ok(None)
}

/// T14 Tags & releases: Stable, beta and release candidate suggestions; beta marked pre-release.
fn releases(bench: &Bench) -> Checked {
    let t = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    ensure!(
        version::suggest(&t(&["v0.1.0"]), Channel::Stable, "v") == "v0.2.0",
        "v0.2.0",
        version::suggest(&t(&["v0.1.0"]), Channel::Stable, "v")
    );
    ensure!(
        version::suggest(&t(&["v0.1.0", "v0.2.0-beta.1"]), Channel::Beta, "v") == "v0.2.0-beta.2",
        "v0.2.0-beta.2",
        version::suggest(&t(&["v0.1.0", "v0.2.0-beta.1"]), Channel::Beta, "v")
    );
    let after_rc = version::suggest(&t(&["v0.9.0", "v1.0.0-rc.1"]), Channel::Beta, "v");
    ensure!(after_rc == "v1.0.0-rc.2", "v1.0.0-rc.2", after_rc);
    let z = bench
        .sb
        .zip("selftest-app-v4.zip", &[("main.py", b"print(4)\n", 0o644)]);
    pipeline::stage(&bench.sb.ctx, &bench.req(&z, Mode::Update)).map_err(|e| fail("staged", e))?;
    pipeline::push(
        &bench.sb.ctx,
        &bench.preq(Mode::Update, "v0.2.0-beta.1", Channel::Beta, None),
    )
    .map_err(|e| fail("pushed beta", e))?;
    let rel = bench.sb.fake.releases(&bench.sb.owner, "selftest-app");
    ensure!(
        rel.contains(&("v0.2.0-beta.1".to_string(), true)),
        "beta release marked pre-release",
        format!("{rel:?}")
    );
    Ok(None)
}

/// T15 Archive: Correct name; never overwrites; Archive Only pushes nothing.
fn archiving(bench: &Bench) -> Checked {
    let archived = bench
        .sb
        .ctx
        .config
        .archive_root()
        .join("selftest-app/selftest-app-v0.1.0.zip");
    ensure!(
        archived.exists(),
        "zip archived as selftest-app-v0.1.0.zip",
        "not found"
    );
    let bare = bench.sb.fake.bare(&bench.sb.owner, "selftest-app");
    let before = git::git_bare(&bare, &["rev-list", "--count", "main"]).stdout_trim();
    for _ in 0..2 {
        let z = bench.sb.zip("old.zip", &[("a.txt", b"a", 0o644)]);
        pipeline::archive_only(&bench.sb.ctx, &z, "selftest-app", Some("v0.0.1"), true)
            .map_err(|e| fail("archived", e))?;
    }
    let dir = bench.sb.ctx.config.archive_root().join("selftest-app");
    ensure!(
        dir.join("selftest-app-v0.0.1.zip").exists()
            && dir.join("selftest-app-v0.0.1-2.zip").exists(),
        "no overwrite",
        "file overwritten"
    );
    let after = git::git_bare(&bare, &["rev-list", "--count", "main"]).stdout_trim();
    ensure!(before == after, "nothing pushed", "a commit appeared");
    Ok(None)
}

/// T16 History: Pushes recorded; Pushed today count correct.
fn history(bench: &Bench) -> Checked {
    let h = History::load(&bench.sb.ctx.paths);
    ensure!(
        h.pushes.len() == 3,
        "3 pushes recorded",
        format!("{}", h.pushes.len())
    );
    // (A self-test over midnight has pushes on two days.)
    let today = util::today();
    let on_today = h.pushes.iter().filter(|p| p.date() == today).count();
    let counted = h.on_date(&today).len();
    ensure!(
        counted == on_today,
        format!("{on_today} pushes today"),
        format!("{counted}")
    );
    Ok(None)
}

/// T17 Settings & state: Corrupt JSON recovered; atomic private writes.
fn state_files(bench: &Bench) -> Checked {
    let p = bench.tmp.join("state.json");
    std::fs::write(&p, "{broken").ok();
    let v: std::collections::BTreeMap<String, String> = util::read_json_or_default(&p);
    ensure!(
        v.is_empty() && !p.exists(),
        "recovered with a backup",
        "corrupt file still in place"
    );
    util::atomic_write(&p, b"{}").map_err(|e| fail("written", e))?;
    ensure!(mode_of(&p) == 0o600, "0600", format!("{:o}", mode_of(&p)));
    Ok(None)
}

/// T18 Bug report: Redaction removes tokens, secrets and home path.
fn redaction(_: &Bench) -> Checked {
    let rc = RedactContext {
        home: "/home/selftest".into(),
        username: "selftest".into(),
        hostname: "st-host".into(),
        logins: vec!["st-user".into()],
        repos: vec![("st-repo".into(), true)],
        ..Default::default()
    };
    let tok = fake_token();
    let out = report::redact(
        &format!("/home/selftest st-host st-user st-repo {tok} a@b.io 10.0.0.1"),
        &rc,
    );
    for bad in [
        "/home/", "st-host", "st-user", "st-repo", &tok, "a@b.io", "10.0.0.1",
    ] {
        ensure!(!out.contains(bad), format!("{bad} removed"), out.clone());
    }
    Ok(None)
}

/// T19 Run/Editor: A terminal launcher is found.
fn terminal(_: &Bench) -> Checked {
    match pipeline::terminal_available() {
        Some(_) => Ok(None),
        None => Ok(Some(
            "no terminal app found (Run needs konsole or similar)".into(),
        )),
    }
}

/// T20 Self-update: Update channels; version comparison; checksum mismatch and bad signatures rejected.
fn updates(bench: &Bench) -> Checked {
    ensure!(
        updater::is_newer("v9.0.0", APP_VERSION, false)
            && !updater::is_newer("v0.0.1", APP_VERSION, true),
        "newer detected, older never offered",
        "wrong comparison"
    );
    ensure!(
        !updater::is_newer("v9.0.0-beta.1", APP_VERSION, false)
            && updater::is_newer("v9.0.0-beta.1", APP_VERSION, true),
        "Stable skips betas, Beta offers them",
        "wrong channel handling"
    );
    let f = bench.tmp.join("bin");
    std::fs::write(&f, "x").ok();
    ensure!(
        updater::verify_checksum(&f, &format!("{}  bin", "0".repeat(64))).is_err(),
        "mismatch rejected",
        "accepted"
    );
    let keys = crate::signing::trusted_keys();
    ensure!(
        keys.len() == 2,
        "both signing keys built in",
        "signing keys missing"
    );
    let sums = format!(
        "{}  {}\n",
        updater::sha256_hex(&f).unwrap_or_default(),
        updater::ASSET
    );
    ensure!(
        updater::verify_download(&f, sums.as_bytes(), "not a signature", &keys, "v9.0.0").is_err(),
        "unsigned download rejected",
        "accepted without a signature"
    );
    Ok(None)
}

/// T21 Uninstall: Each level lists exactly its paths; Everything is guarded.
fn uninstalling(bench: &Bench) -> Checked {
    let home = bench.tmp.join("home");
    let paths = AppPaths::under(&home.join("app"));
    paths.ensure().map_err(|e| fail("paths", e))?;
    let ws = home.join("GitHub_Projects");
    std::fs::create_dir_all(ws.join("p")).ok();
    let cfg = Config {
        workspace_dir: ws.display().to_string(),
        ..Config::default()
    };
    let inst = InstallPaths::under(&home);
    for lvl in [uninstall::Level::AppOnly, uninstall::Level::AppAndData] {
        let p = uninstall::plan(lvl, &paths, &cfg, &inst, &home);
        ensure!(
            p.items.iter().all(|i| !i.path.starts_with(&ws)),
            "workspace untouched",
            format!("{lvl:?} includes workspace")
        );
    }
    let e = uninstall::plan(uninstall::Level::Everything, &paths, &cfg, &inst, &home);
    ensure!(
        uninstall::execute(&e, false, false).is_err(),
        "needs typed confirmation",
        "ran without it"
    );
    ensure!(
        !uninstall::workspace_refusals(&home, &home).is_empty(),
        "home folder refused",
        "allowed"
    );
    ensure!(ws.join("p").exists(), "projects intact", "deleted");
    Ok(None)
}

/// T22 Settings & state: Single-instance lock and pending hand-off.
fn one_copy(bench: &Bench) -> Checked {
    let paths = AppPaths::under(&bench.tmp.join("inst"));
    let g = instance::acquire(&paths).map_err(|e| fail("lock", e))?;
    ensure!(
        matches!(g, instance::Acquire::First(_)),
        "first copy gets the lock",
        "didn't"
    );
    ensure!(
        matches!(
            instance::acquire(&paths),
            Ok(instance::Acquire::AlreadyRunning)
        ),
        "second copy refused",
        "allowed"
    );
    let z = bench.tmp.join("h.zip");
    std::fs::write(&z, "z").ok();
    instance::hand_off(&paths, &z).map_err(|e| fail("hand-off", e))?;
    ensure!(
        instance::take_pending(&paths).len() == 1,
        "zip handed over",
        "not received"
    );
    Ok(None)
}

/// T23 Settings & state: Privacy: no token in logs or reports; private files; clean Run environment.
fn privacy(bench: &Bench) -> Checked {
    let tok = fake_token();
    bench.sb.ctx.log.info("selftest", &format!("planted {tok}"));
    let log_text = std::fs::read_to_string(bench.sb.ctx.paths.log_file()).unwrap_or_default();
    ensure!(
        !log_text.contains(&tok),
        "token absent from log file",
        "token found in log"
    );
    let rc = RedactContext::local(&bench.sb.ctx.workspace());
    let rep = report::build_report(
        &report::ReportInput {
            title: "privacy check".into(),
            log_lines: bench.sb.ctx.log.last_lines(500),
            ..Default::default()
        },
        &rc,
    );
    ensure!(
        !rep.contains(&tok),
        "token absent from report",
        "token in report"
    );
    let home = util::home_dir().display().to_string();
    ensure!(
        home.len() < 2 || !rep.contains(&home),
        "home path absent",
        "home path in report"
    );
    ensure!(
        mode_of(&bench.sb.ctx.paths.state_dir) == 0o700,
        "state folder 0700",
        format!("{:o}", mode_of(&bench.sb.ctx.paths.state_dir))
    );
    ensure!(
        mode_of(&bench.sb.ctx.paths.log_file()) == 0o600,
        "log 0600",
        format!("{:o}", mode_of(&bench.sb.ctx.paths.log_file()))
    );
    ensure!(
        mode_of(&bench.sb.ctx.paths.projects_file()) == 0o600,
        "projects.json 0600",
        format!("{:o}", mode_of(&bench.sb.ctx.paths.projects_file()))
    );
    // What a project's code gets from Run: none of this computer's
    // token-like variables. (Looked at, never set: changing the environment
    // while the app's other work reads it isn't safe.)
    ensure!(
        proc::is_sensitive_env("GITHUB_TOKEN_STOWLOCK_SELFTEST"),
        "a token-like name recognised",
        "not recognised"
    );
    let o = proc::run(
        "env",
        &["-0"],
        &Opts {
            scrub_env: true,
            timeout: Some(std::time::Duration::from_secs(10)),
            ..Default::default()
        },
    );
    ensure!(o.ok(), "the environment listed", "env didn't run");
    let left: Vec<&str> = o
        .stdout
        .split('\0')
        .filter_map(|l| l.split_once('=').map(|(name, _)| name))
        // StowLock's own two, so gh never stops to ask.
        .filter(|n| !["GH_PROMPT_DISABLED", "GH_NO_UPDATE_NOTIFIER"].contains(n))
        .filter(|n| proc::is_sensitive_env(n))
        .collect();
    ensure!(
        left.is_empty(),
        "token-like variables removed",
        format!("passed through: {}", left.join(", "))
    );
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The AI fix prompt names each check's code: those files exist.
    #[test]
    fn each_check_names_code_that_exists() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for (i, c) in CHECKS.iter().enumerate() {
            assert_eq!(c.id, format!("T{:02}", i + 1), "in order");
            for m in c.module.split(" / ") {
                assert!(src.join(m).is_file(), "{}: no src/{m}", c.id);
            }
        }
    }
}
