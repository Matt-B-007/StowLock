// SPDX-License-Identifier: GPL-3.0-or-later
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
            let conf = github_fonts_conf(real.path(), &e2, Path::new("/usr/share/fonts")).unwrap();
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

/// A step stopped at StowLock's time limit: said as such (nothing failed),
/// with what to do, not as a project failure.
#[test]
fn a_step_past_the_time_limit_is_said_as_such() {
    let d = tempfile::tempdir().unwrap();
    let wf = d.path().join(".github/workflows");
    std::fs::create_dir_all(&wf).unwrap();
    std::fs::write(
        wf.join("ci.yml"),
        "on: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Slow tests\n        run: echo 'test_a PASSED'; sleep 5\n",
    )
    .unwrap();
    std::fs::write(d.path().join("main.py"), "print(1)\n").unwrap();
    let log = Logger::new(None);
    let mut e = env(&log);
    e.timeout_secs = 2;
    let r = run_tests(d.path(), Stack::Python, &e);
    assert_eq!(r.status, TestStatus::Failed);
    assert!(
        r.summary.contains("ran past StowLock's 2.0 s limit"),
        "{}",
        r.summary
    );
    assert!(r.summary.contains(TIME_LIMIT), "{}", r.summary);
    assert!(
        r.hint
            .as_deref()
            .is_some_and(|h| h.contains("Test time limit")),
        "{:?}",
        r.hint
    );
}

/// A step stopped at its workflow's own `timeout-minutes`: GitHub stops it
/// there too, so it's a failure to fix, not StowLock's limit.
#[test]
fn a_step_past_its_workflows_own_limit_is_the_projects_to_fix() {
    let d = tempfile::tempdir().unwrap();
    let wf = d.path().join(".github/workflows");
    std::fs::create_dir_all(&wf).unwrap();
    std::fs::write(
        wf.join("ci.yml"),
        "on: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - name: Slow tests\n        timeout-minutes: 1\n        run: sleep 75\n",
    )
    .unwrap();
    std::fs::write(d.path().join("main.py"), "print(1)\n").unwrap();
    let log = Logger::new(None);
    let mut e = env(&log);
    e.timeout_secs = 600;
    let r = run_tests(d.path(), Stack::Python, &e);
    assert_eq!(r.status, TestStatus::Failed);
    assert!(
        r.summary.contains("ran past its workflow's 1 min limit"),
        "{}",
        r.summary
    );
    assert!(!r.summary.contains(TIME_LIMIT), "{}", r.summary);
    assert!(
        r.hint
            .as_deref()
            .is_some_and(|h| h.contains("Raise timeout-minutes")),
        "{:?}",
        r.hint
    );
}
