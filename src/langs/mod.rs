// SPDX-License-Identifier: GPL-3.0-or-later
//! Built-in checks for the languages beyond Rust, Node, Python and Go, for
//! projects without a GitHub workflow StowLock can run: what to run, in a
//! copy of the project (so builds never leave files in what gets pushed),
//! with each tool's downloads kept in a cache between checks.

use crate::detect::Stack;
use crate::proc;
use std::path::{Path, PathBuf};

mod plan;
pub use plan::plan;

/// One command of a language's checks.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub prog: String,
    pub args: Vec<String>,
    /// What the row says while it runs ("Run the tests").
    pub label: String,
}

impl Step {
    fn new(label: &str, prog: &str, args: &[&str]) -> Self {
        Step {
            prog: prog.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
            label: label.into(),
        }
    }
}

/// What to run for a project.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub steps: Vec<Step>,
    /// Folders (under the copy) with JUnit XML reports to count tests from.
    pub junit: Vec<PathBuf>,
    /// Checks StowLock does itself (a website's links), before the steps.
    pub builtin_web: bool,
}

/// Why a project's checks can't run here.
#[derive(Debug, Clone, PartialEq)]
pub struct Skip {
    pub summary: String,
    pub hint: Option<String>,
}

/// How to install a tool on CachyOS / Arch: the package, or for tools only
/// in the AUR, the AUR command.
pub fn install_hint(tool: &str) -> String {
    let aur = |p: &str| format!("paru -S {p}  (from the AUR)");
    match tool {
        "java" | "javac" => "sudo pacman -S jdk-openjdk".into(),
        "mvn" => "sudo pacman -S maven".into(),
        "gradle" => "sudo pacman -S gradle".into(),
        "kotlinc" => "sudo pacman -S kotlin".into(),
        "cmake" | "ctest" => "sudo pacman -S cmake".into(),
        "meson" => "sudo pacman -S meson".into(),
        "make" => "sudo pacman -S make".into(),
        "gcc" | "cc" | "c++" | "g++" => "sudo pacman -S gcc".into(),
        "dotnet" => "sudo pacman -S dotnet-sdk".into(),
        "ruby" => "sudo pacman -S ruby".into(),
        "bundle" => "sudo pacman -S ruby-bundler".into(),
        "php" => "sudo pacman -S php".into(),
        "composer" => "sudo pacman -S composer".into(),
        "swift" => aur("swift-bin"),
        "dart" => "sudo pacman -S dart".into(),
        "flutter" => aur("flutter-bin"),
        "elixir" | "mix" => "sudo pacman -S elixir".into(),
        "deno" => "sudo pacman -S deno".into(),
        "bun" => aur("bun-bin"),
        "node" => "sudo pacman -S nodejs".into(),
        "bash" => "sudo pacman -S bash".into(),
        other => format!("sudo pacman -S {other}"),
    }
}

fn missing(tool: &str, what: &str) -> Skip {
    Skip {
        summary: format!("Skipped: {tool} isn't installed (it {what})"),
        hint: Some(install_hint(tool)),
    }
}

fn need(tool: &str, what: &str) -> Result<(), Skip> {
    if proc::which(tool).is_some() {
        Ok(())
    } else {
        Err(missing(tool, what))
    }
}

/// Where each tool keeps its downloads during checks: one cache per
/// project, kept between checks (so dependencies download once).
pub fn cache_env(pkg: &Path) -> Vec<(String, String)> {
    let p = |s: &str| pkg.join(s).display().to_string();
    vec![
        ("GRADLE_USER_HOME".into(), p("gradle")),
        (
            "MAVEN_ARGS".into(),
            format!("-Dmaven.repo.local={}", p("m2")),
        ),
        ("BUNDLE_PATH".into(), p("bundle")),
        ("GEM_HOME".into(), p("gems")),
        ("COMPOSER_HOME".into(), p("composer")),
        ("COMPOSER_CACHE_DIR".into(), p("composer/cache")),
        ("PUB_CACHE".into(), p("pub")),
        ("MIX_HOME".into(), p("mix")),
        ("HEX_HOME".into(), p("hex")),
        ("DENO_DIR".into(), p("deno")),
        ("BUN_INSTALL_CACHE_DIR".into(), p("bun")),
        ("NUGET_PACKAGES".into(), p("nuget")),
        ("DOTNET_CLI_HOME".into(), p("dotnet")),
        ("DOTNET_CLI_TELEMETRY_OPTOUT".into(), "1".into()),
        ("DOTNET_NOLOGO".into(), "1".into()),
        ("DOTNET_SKIP_FIRST_TIME_EXPERIENCE".into(), "1".into()),
        ("FLUTTER_SUPPRESS_ANALYTICS".into(), "true".into()),
        ("DART_SUPPRESS_ANALYTICS".into(), "true".into()),
        // Plain output, so the test counts can be read.
        ("NO_COLOR".into(), "1".into()),
    ]
    .into_iter()
    // Composer refuses to run its scripts as root unless told it may.
    .chain(running_as_root().then(|| ("COMPOSER_ALLOW_SUPERUSER".to_string(), "1".to_string())))
    .collect()
}

fn running_as_root() -> bool {
    // SAFETY: geteuid has no preconditions.
    unsafe { libc::geteuid() == 0 }
}

/// Is this folder (at the top of a project) something the language's own
/// tools make? Only those stay out of the copy: "bin" is build output in
/// .NET, but it's where a Dart app or a shell project keeps its code, and a
/// C project's "vendor" is code it builds with.
fn built_here(project: &Path, stack: Stack, folder: &str) -> bool {
    match folder {
        ".git" | "node_modules" | "target" => true,
        ".gradle" => matches!(stack, Stack::Java | Stack::Kotlin),
        "bin" | "obj" => stack == Stack::CSharp,
        "vendor" => stack == Stack::Php,
        "_build" | "deps" => stack == Stack::Elixir,
        ".dart_tool" => matches!(stack, Stack::Dart | Stack::Flutter),
        ".build" => stack == Stack::Swift,
        "build" => match stack {
            Stack::Java | Stack::Kotlin | Stack::Dart | Stack::Flutter => true,
            // Some C projects keep scripts in "build": only one a build was
            // made in stays out.
            Stack::Cpp => ["CMakeCache.txt", "build.ninja"]
                .iter()
                .any(|f| project.join(folder).join(f).is_file()),
            _ => false,
        },
        _ => false,
    }
}

/// Copy the project to `to` for the checks (without .git and what its
/// language's tools build), replacing what was there.
pub fn copy_for_checks(from: &Path, to: &Path, stack: Stack) -> std::io::Result<()> {
    if to.exists() {
        std::fs::remove_dir_all(to)?;
    }
    std::fs::create_dir_all(to)?;
    let walk = walkdir::WalkDir::new(from)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| {
            !(e.depth() == 1 && built_here(from, stack, &e.file_name().to_string_lossy()))
        });
    for e in walk.flatten() {
        let rel = e.path().strip_prefix(from).unwrap_or(e.path());
        let dest = to.join(rel);
        let ft = e.file_type();
        if ft.is_dir() {
            std::fs::create_dir_all(&dest)?;
        } else if ft.is_symlink() {
            if let Ok(t) = std::fs::read_link(e.path()) {
                let _ = std::os::unix::fs::symlink(t, &dest);
            }
        } else {
            std::fs::copy(e.path(), &dest)?;
        }
    }
    Ok(())
}

/// Files under `dir` with one of these extensions (not in build folders),
/// relative to `dir`, sorted.
pub fn files_with(dir: &Path, exts: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_entry(|e| {
            let n = e.file_name().to_string_lossy();
            e.depth() == 0
                || !matches!(
                    n.as_ref(),
                    ".git" | "node_modules" | "vendor" | "target" | "build" | "_build" | "deps"
                )
        })
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| exts.contains(&x))
        })
        .filter_map(|e| {
            e.path()
                .strip_prefix(dir)
                .ok()
                .map(|p| p.display().to_string())
        })
        .collect();
    v.sort();
    v
}

/// Shell scripts: .sh/.bash files, and files that start with a sh/bash
/// shebang.
pub fn shell_scripts(dir: &Path) -> Vec<String> {
    let mut v = files_with(dir, &["sh", "bash"]);
    for e in walkdir::WalkDir::new(dir)
        .max_depth(3)
        .into_iter()
        .filter_entry(|e| e.file_name() != ".git")
        .flatten()
    {
        if !e.file_type().is_file() || e.path().extension().is_some() {
            continue;
        }
        let head = std::fs::read(e.path())
            .ok()
            .map(|b| String::from_utf8_lossy(&b[..b.len().min(64)]).to_string())
            .unwrap_or_default();
        let first = head.lines().next().unwrap_or("");
        if first.starts_with("#!")
            && (first.ends_with("/sh") || first.contains("bash") || first.ends_with(" sh"))
        {
            if let Ok(rel) = e.path().strip_prefix(dir) {
                v.push(rel.display().to_string());
            }
        }
    }
    v.sort();
    v.dedup();
    v
}

/// Test counts from JUnit XML reports (Gradle, Maven): (passed, failed,
/// skipped), or None without any reports.
pub fn junit_counts(dirs: &[PathBuf]) -> Option<(u64, u64, u64)> {
    let re = crate::re!(r#"<testsuite\b[^>]*>"#);
    let attr = |tag: &str, name: &str| -> u64 {
        regex::Regex::new(&format!(r#"\b{name}="(\d+)""#))
            .ok()
            .and_then(|r| r.captures(tag).and_then(|c| c[1].parse().ok()))
            .unwrap_or(0)
    };
    let (mut t, mut f, mut s, mut found) = (0, 0, 0, false);
    for d in dirs {
        for e in walkdir::WalkDir::new(d).into_iter().flatten() {
            if e.path().extension().is_none_or(|x| x != "xml") {
                continue;
            }
            let Ok(x) = std::fs::read_to_string(e.path()) else {
                continue;
            };
            // The first <testsuite> of each file (nested suites repeat it).
            if let Some(m) = re.find(&x) {
                let tag = m.as_str();
                found = true;
                t += attr(tag, "tests");
                f += attr(tag, "failures") + attr(tag, "errors");
                s += attr(tag, "skipped");
            }
        }
    }
    found.then(|| (t.saturating_sub(f + s), f, s))
}

/// A plain website's own check: every page's links to files in the site
/// (src= and href=) point at files that exist. Returns what it found, and
/// whether all was well.
pub fn check_website(dir: &Path) -> (bool, String) {
    let pages = files_with(dir, &["html", "htm"]);
    let css = files_with(dir, &["css"]);
    let re = crate::re!(r#"(?i)\b(?:src|href)\s*=\s*["']([^"'#?]+)"#);
    let url_re = crate::re!(r#"url\(\s*["']?([^"')#?]+)"#);
    let mut broken: Vec<String> = Vec::new();
    let mut checked = 0;
    let is_local = |l: &str| {
        let l = l.trim();
        !(l.is_empty()
            || l.contains("://")
            || l.starts_with("//")
            || l.starts_with("mailto:")
            || l.starts_with("tel:")
            || l.starts_with("data:")
            || l.starts_with("javascript:")
            || l.contains("{{")
            || l.contains("${"))
    };
    let mut check = |from: &str, link: &str, broken: &mut Vec<String>| {
        if !is_local(link) {
            return;
        }
        checked += 1;
        let base = Path::new(from).parent().unwrap_or(Path::new(""));
        let target = if let Some(abs) = link.strip_prefix('/') {
            dir.join(abs)
        } else {
            dir.join(base).join(link)
        };
        let ok = target.exists() || target.join("index.html").exists();
        if !ok {
            broken.push(format!("{from}: {link} doesn't exist"));
        }
    };
    for p in &pages {
        let text = std::fs::read_to_string(dir.join(p)).unwrap_or_default();
        for c in re.captures_iter(&text) {
            check(p, &c[1], &mut broken);
        }
    }
    for c_file in &css {
        let text = std::fs::read_to_string(dir.join(c_file)).unwrap_or_default();
        for c in url_re.captures_iter(&text) {
            check(c_file, &c[1], &mut broken);
        }
    }
    let mut out = format!(
        "Checked {} page{} and {checked} link{} to the site's own files\n",
        pages.len(),
        if pages.len() == 1 { "" } else { "s" },
        if checked == 1 { "" } else { "s" }
    );
    for b in &broken {
        out.push_str(&format!("Broken link: {b}\n"));
    }
    (broken.is_empty(), out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::detect_stack;

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for (f, t) in files {
            let p = d.path().join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        }
        d
    }

    #[test]
    fn every_language_is_recognised() {
        let cases: &[(&[(&str, &str)], Stack)] = &[
            (&[("pom.xml", "<project/>")], Stack::Java),
            (&[("build.gradle", "plugins { id 'java' }")], Stack::Java),
            (
                &[(
                    "build.gradle.kts",
                    "plugins { kotlin(\"jvm\") version \"2.0.0\" }",
                )],
                Stack::Kotlin,
            ),
            (
                &[
                    ("src/main/kotlin/App.kt", "fun main() {}"),
                    ("pom.xml", "<project/>"),
                ],
                Stack::Kotlin,
            ),
            (&[("CMakeLists.txt", "project(x)")], Stack::Cpp),
            (&[("meson.build", "project('x', 'c')")], Stack::Cpp),
            (
                &[
                    ("Makefile", "all:\n\tcc main.c"),
                    ("main.c", "int main(){}"),
                ],
                Stack::Cpp,
            ),
            (&[("app.csproj", "<Project/>")], Stack::CSharp),
            (&[("Gemfile", "source 'https://rubygems.org'")], Stack::Ruby),
            (&[("composer.json", "{}")], Stack::Php),
            (
                &[("Package.swift", "// swift-tools-version:5.9")],
                Stack::Swift,
            ),
            (&[("pubspec.yaml", "name: x\n")], Stack::Dart),
            (
                &[(
                    "pubspec.yaml",
                    "name: x\ndependencies:\n  flutter:\n    sdk: flutter\n",
                )],
                Stack::Flutter,
            ),
            (
                &[("mix.exs", "defmodule X.MixProject do end")],
                Stack::Elixir,
            ),
            (&[("deno.json", "{}")], Stack::Deno),
            (&[("package.json", "{}"), ("bun.lock", "")], Stack::Bun),
            (&[("package.json", "{}")], Stack::Node),
            (
                &[("index.html", "<html></html>"), ("style.css", "")],
                Stack::Web,
            ),
            (&[("install.sh", "#!/bin/sh\necho hi\n")], Stack::Shell),
            (&[("main.rb", "puts 1")], Stack::Ruby),
            (&[("index.php", "<?php echo 1;")], Stack::Php),
            (&[("Main.java", "class Main {}")], Stack::Java),
            (&[("main.cpp", "int main(){}")], Stack::Cpp),
            (&[("notes.md", "hi")], Stack::Other),
        ];
        for (files, want) in cases {
            let d = project(files);
            assert_eq!(detect_stack(d.path()), *want, "{files:?}");
        }
        // Every kind has its own name.
        for s in Stack::ALL {
            assert_eq!(
                Stack::ALL.iter().filter(|o| o.name() == s.name()).count(),
                1,
                "{s:?}"
            );
        }
    }

    /// The top folders of a project that make it into the copy.
    fn copied(files: &[(&str, &str)], stack: Stack) -> Vec<String> {
        let d = project(files);
        let to = tempfile::tempdir().unwrap();
        let to = to.path().join("copy");
        copy_for_checks(d.path(), &to, stack).unwrap();
        let mut v: Vec<String> = std::fs::read_dir(&to)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        v.sort();
        v
    }

    /// Checks run in a copy without build output, but with all of the
    /// project's own code (bin, vendor, deps and build were always left out).
    #[test]
    fn the_copy_has_all_the_code() {
        let files = [
            (".git/HEAD", "ref"),
            ("bin/main", "x"),
            ("build/a", "x"),
            ("deps/a", "x"),
            ("node_modules/a", "x"),
            ("src/a", "x"),
            ("vendor/a", "x"),
        ];
        let of = |stack| copied(&files, stack).join(" ");
        assert_eq!(of(Stack::Shell), "bin build deps src vendor");
        assert_eq!(of(Stack::Web), "bin build deps src vendor");
        assert_eq!(of(Stack::Cpp), "bin build deps src vendor");
        assert_eq!(of(Stack::Dart), "bin deps src vendor");
        assert_eq!(of(Stack::CSharp), "build deps src vendor");
        assert_eq!(of(Stack::Php), "bin build deps src");
        assert_eq!(of(Stack::Elixir), "bin build src vendor");
        assert_eq!(of(Stack::Java), "bin deps src vendor");
        // A folder CMake built in is left out.
        assert_eq!(
            copied(&[("build/CMakeCache.txt", ""), ("a.c", "")], Stack::Cpp),
            ["a.c"]
        );
    }

    /// A shell project whose scripts are all in bin/ is checked. (It was
    /// skipped: "no shell scripts found".)
    #[test]
    fn scripts_in_bin_are_checked() {
        let d = project(&[("bin/tool", "#!/bin/sh\necho hi\n")]);
        let to = tempfile::tempdir().unwrap();
        let (work, build) = (to.path().join("work"), to.path().join("build"));
        copy_for_checks(d.path(), &work, Stack::Shell).unwrap();
        let p = plan(&work, Stack::Shell, &build).unwrap();
        assert!(p.steps[0].args.contains(&"bin/tool".to_string()));
    }

    #[test]
    fn plans_say_what_runs() {
        let build = tempfile::tempdir().unwrap();
        let d = project(&[("CMakeLists.txt", "project(x)")]);
        if proc::which("cmake").is_some() {
            let p = plan(d.path(), Stack::Cpp, build.path()).unwrap();
            assert_eq!(p.steps.len(), 3);
            assert_eq!(p.steps[2].prog, "ctest");
        }
        let d = project(&[("index.html", "<a href=\"missing.html\">x</a>")]);
        let p = plan(d.path(), Stack::Web, build.path()).unwrap();
        assert!(p.builtin_web);
        let (ok, out) = check_website(d.path());
        assert!(!ok);
        assert!(out.contains("missing.html doesn't exist"), "{out}");
        let d = project(&[
            ("index.html", "<link href=\"css/a.css\"><img src=\"/img/x.png\"><a href=\"https://example.com\">x</a><a href=\"#top\">t</a>"),
            ("css/a.css", "body{background:url('../img/x.png')}"),
            ("img/x.png", ""),
        ]);
        let (ok, out) = check_website(d.path());
        assert!(ok, "{out}");
        assert!(out.contains("3 links"), "{out}");
        // A missing tool says how to get it.
        if proc::which("swift").is_none() {
            let d = project(&[("Package.swift", "")]);
            let e = plan(d.path(), Stack::Swift, build.path()).unwrap_err();
            assert!(e.summary.contains("swift isn't installed"), "{e:?}");
            assert_eq!(e.hint.as_deref(), Some("paru -S swift-bin  (from the AUR)"));
        }
    }

    #[test]
    fn junit_reports_are_counted() {
        let d = project(&[
            ("build/test-results/test/TEST-a.xml", "<?xml version=\"1.0\"?><testsuite name=\"A\" tests=\"5\" skipped=\"1\" failures=\"1\" errors=\"0\"></testsuite>"),
            ("build/test-results/test/TEST-b.xml", "<testsuite name=\"B\" tests=\"3\" skipped=\"0\" failures=\"0\" errors=\"0\"/>"),
        ]);
        assert_eq!(
            junit_counts(&[d.path().join("build/test-results")]),
            Some((6, 1, 1))
        );
        assert_eq!(junit_counts(&[d.path().join("nothing")]), None);
    }

    #[test]
    fn shell_scripts_include_shebang_files() {
        let d = project(&[
            ("a.sh", "echo"),
            ("tool", "#!/usr/bin/env bash\necho"),
            ("notes", "plain"),
        ]);
        assert_eq!(shell_scripts(d.path()), vec!["a.sh", "tool"]);
    }
}
