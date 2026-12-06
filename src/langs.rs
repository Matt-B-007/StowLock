// SPDX-License-Identifier: GPL-3.0-or-later
//! Built-in checks for the languages beyond Rust, Node, Python and Go, for
//! projects without a GitHub workflow StowLock can run: what to run, in a
//! copy of the project (so builds never leave files in what gets pushed),
//! with each tool's downloads kept in a cache between checks.

use crate::detect::Stack;
use crate::proc;
use std::path::{Path, PathBuf};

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
    /// Environment for every step (the download caches).
    pub env: Vec<(String, String)>,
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

/// Copy the project to `to` for the checks (without .git and build
/// folders), replacing what was there.
pub fn copy_for_checks(from: &Path, to: &Path) -> std::io::Result<()> {
    let skip = |n: &str| {
        matches!(
            n,
            ".git"
                | "node_modules"
                | "target"
                | ".gradle"
                | "_build"
                | "deps"
                | ".dart_tool"
                | ".build"
                | "vendor"
                | "obj"
                | "bin"
                | "build"
        )
    };
    if to.exists() {
        std::fs::remove_dir_all(to)?;
    }
    std::fs::create_dir_all(to)?;
    let walk = walkdir::WalkDir::new(from)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !(e.depth() == 1 && skip(&e.file_name().to_string_lossy())));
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

/// Run a command once per file (they're passed as arguments), stopping at
/// the first that fails.
fn each_file(label: &str, cmd: &str, files: &[String]) -> Step {
    let mut args = vec![
        "-c".to_string(),
        format!("for f in \"$@\"; do {cmd} \"$f\" || exit 1; done"),
        "sh".to_string(),
    ];
    args.extend(files.iter().cloned());
    Step {
        prog: "sh".into(),
        args,
        label: label.into(),
    }
}

/// The checks for a project of these languages. `work` is the copy they run
/// in; `build` a folder kept between checks for build output.
pub fn plan(work: &Path, stack: Stack, build: &Path) -> Result<Plan, Skip> {
    let has = |f: &str| work.join(f).is_file();
    let has_dir = |f: &str| work.join(f).is_dir();
    let text = |f: &str| std::fs::read_to_string(work.join(f)).unwrap_or_default();
    let exe = |f: &str| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(work.join(f)).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    };
    let b = |s: &str| build.join(s).display().to_string();
    let mut steps: Vec<Step> = Vec::new();
    let mut junit: Vec<PathBuf> = Vec::new();
    let mut builtin_web = false;
    match stack {
        Stack::Java | Stack::Kotlin => {
            if has("pom.xml") {
                let mvn = if has("mvnw") && exe("mvnw") {
                    "./mvnw"
                } else {
                    need("mvn", "builds Maven projects")?;
                    "mvn"
                };
                need("java", "runs Java")?;
                steps.push(Step::new(
                    "Build and run the tests (Maven)",
                    mvn,
                    &["-B", "--no-transfer-progress", "test"],
                ));
            } else if [
                "build.gradle",
                "build.gradle.kts",
                "settings.gradle",
                "settings.gradle.kts",
            ]
            .iter()
            .any(|g| has(g))
            {
                let gradle = if has("gradlew") && exe("gradlew") {
                    "./gradlew"
                } else {
                    need("gradle", "builds Gradle projects")?;
                    "gradle"
                };
                need("java", "runs Java and Gradle")?;
                steps.push(Step::new(
                    "Build and run the tests (Gradle)",
                    gradle,
                    &["test", "--no-daemon", "--console=plain"],
                ));
                junit.push("build/test-results".into());
                for sub in std::fs::read_dir(work).into_iter().flatten().flatten() {
                    if sub.path().join("build.gradle").is_file()
                        || sub.path().join("build.gradle.kts").is_file()
                    {
                        junit.push(PathBuf::from(sub.file_name()).join("build/test-results"));
                    }
                }
            } else if stack == Stack::Kotlin {
                need("kotlinc", "compiles Kotlin")?;
                let files = files_with(work, &["kt"]);
                let out = b("kotlin-out.jar");
                let mut args = files.clone();
                args.extend(["-d".to_string(), out]);
                steps.push(Step {
                    prog: "kotlinc".into(),
                    args,
                    label: "Compile the Kotlin files".into(),
                });
            } else {
                need("javac", "compiles Java")?;
                let files = files_with(work, &["java"]);
                let mut args = vec!["-d".to_string(), b("java-classes")];
                args.extend(files);
                steps.push(Step {
                    prog: "javac".into(),
                    args,
                    label: "Compile the Java files".into(),
                });
            }
        }
        Stack::Cpp => {
            if has("CMakeLists.txt") {
                need("cmake", "builds CMake projects")?;
                let dir = b("cmake-build");
                steps.push(Step::new(
                    "Configure (CMake)",
                    "cmake",
                    &["-S", ".", "-B", &dir, "-DCMAKE_BUILD_TYPE=Debug"],
                ));
                steps.push(Step::new(
                    "Build",
                    "cmake",
                    &["--build", &dir, "--parallel"],
                ));
                steps.push(Step::new(
                    "Run the tests (CTest)",
                    "ctest",
                    &[
                        "--test-dir",
                        &dir,
                        "--output-on-failure",
                        "--no-tests=ignore",
                    ],
                ));
            } else if has("meson.build") {
                need("meson", "builds Meson projects")?;
                let dir = b("meson-build");
                if build.join("meson-build").join("build.ninja").is_file() {
                    steps.push(Step::new(
                        "Configure (Meson)",
                        "meson",
                        &["setup", "--reconfigure", &dir],
                    ));
                } else {
                    steps.push(Step::new("Configure (Meson)", "meson", &["setup", &dir]));
                }
                steps.push(Step::new("Build", "meson", &["compile", "-C", &dir]));
                steps.push(Step::new(
                    "Run the tests",
                    "meson",
                    &["test", "-C", &dir, "--print-errorlogs"],
                ));
            } else if has("Makefile") || has("makefile") || has("GNUmakefile") {
                need("make", "builds Makefile projects")?;
                let mk = text("Makefile") + &text("makefile") + &text("GNUmakefile");
                let target = |t: &str| mk.lines().any(|l| l.starts_with(&format!("{t}:")));
                steps.push(Step::new("Build (make)", "make", &[]));
                if target("test") {
                    steps.push(Step::new("Run the tests (make test)", "make", &["test"]));
                } else if target("check") {
                    steps.push(Step::new("Run the tests (make check)", "make", &["check"]));
                }
            } else {
                // Loose source files: check each compiles.
                let c = files_with(work, &["c"]);
                let cpp = files_with(work, &["cpp", "cc", "cxx"]);
                if !c.is_empty() {
                    need("gcc", "compiles C")?;
                    steps.push(each_file(
                        "Compile each C file",
                        "gcc -fsyntax-only -Wall",
                        &c,
                    ));
                }
                if !cpp.is_empty() {
                    need("g++", "compiles C++")?;
                    steps.push(each_file(
                        "Compile each C++ file",
                        "g++ -fsyntax-only -Wall",
                        &cpp,
                    ));
                }
            }
        }
        Stack::CSharp => {
            need("dotnet", "builds .NET projects")?;
            let projects = files_with(work, &["csproj", "fsproj", "vbproj"]);
            let tests = projects.iter().any(|p| {
                let t = text(p);
                t.contains("Microsoft.NET.Test.Sdk")
                    || t.contains("xunit")
                    || t.contains("NUnit")
                    || t.contains("MSTest")
            });
            if tests {
                steps.push(Step::new(
                    "Build and run the tests",
                    "dotnet",
                    &["test", "--nologo"],
                ));
            } else {
                steps.push(Step::new("Build", "dotnet", &["build", "--nologo"]));
            }
        }
        Stack::Ruby => {
            need("ruby", "runs Ruby")?;
            let files = files_with(work, &["rb", "rake", "gemspec"]);
            if !files.is_empty() {
                let mut args = vec![
                    "-e".to_string(),
                    "ARGV.each { |f| RubyVM::InstructionSequence.compile_file(f) }".to_string(),
                ];
                args.extend(files);
                steps.push(Step {
                    prog: "ruby".into(),
                    args,
                    label: "Check every Ruby file reads".into(),
                });
            }
            let gemfile = has("Gemfile");
            if gemfile {
                need("bundle", "installs a Ruby project's gems")?;
                steps.push(Step::new("Install the gems", "bundle", &["install"]));
            }
            let lock = text("Gemfile.lock") + &text("Gemfile");
            let rake_test = text("Rakefile").contains("TestTask")
                || text("Rakefile").contains("task :test")
                || text("Rakefile").contains("task(:test");
            let run = |args: &[&str]| -> Step {
                if gemfile {
                    let mut a = vec!["exec"];
                    a.extend_from_slice(args);
                    Step::new("Run the tests", "bundle", &a)
                } else {
                    Step::new("Run the tests", args[0], &args[1..])
                }
            };
            if has_dir("spec") && lock.contains("rspec") {
                steps.push(run(&["rspec"]));
            } else if rake_test {
                steps.push(run(&["rake", "test"]));
            } else if has_dir("test") {
                let tests: Vec<String> = files_with(&work.join("test"), &["rb"])
                    .into_iter()
                    .filter(|f| {
                        f.ends_with("_test.rb")
                            || f.rsplit('/').next().is_some_and(|n| n.starts_with("test_"))
                    })
                    .map(|f| format!("test/{f}"))
                    .collect();
                if !tests.is_empty() {
                    let mut args = vec![
                        "-Ilib".to_string(),
                        "-Itest".to_string(),
                        "-e".to_string(),
                        "ARGV.each { |f| require File.expand_path(f) }".to_string(),
                    ];
                    args.extend(tests);
                    let mut s = Step {
                        prog: "ruby".into(),
                        args,
                        label: "Run the tests".into(),
                    };
                    if gemfile {
                        s.args
                            .splice(0..0, ["exec".to_string(), "ruby".to_string()]);
                        s.prog = "bundle".into();
                    }
                    steps.push(s);
                }
            }
        }
        Stack::Php => {
            need("php", "runs PHP")?;
            let files = files_with(work, &["php"]);
            if !files.is_empty() {
                steps.push(each_file(
                    "Check every PHP file reads (php -l)",
                    "php -l",
                    &files,
                ));
            }
            if has("composer.json") {
                need("composer", "installs a PHP project's packages")?;
                steps.push(Step::new(
                    "Install the packages",
                    "composer",
                    &[
                        "install",
                        "--no-interaction",
                        "--no-progress",
                        "--prefer-dist",
                    ],
                ));
                let v: serde_json::Value =
                    serde_json::from_str(&text("composer.json")).unwrap_or_default();
                if v.get("scripts").and_then(|s| s.get("test")).is_some() {
                    steps.push(Step::new(
                        "Run the tests (composer test)",
                        "composer",
                        &["test"],
                    ));
                } else if text("composer.json").contains("pestphp/pest") {
                    steps.push(Step::new("Run the tests (Pest)", "vendor/bin/pest", &[]));
                } else if text("composer.json").contains("phpunit/phpunit") {
                    steps.push(Step::new(
                        "Run the tests (PHPUnit)",
                        "vendor/bin/phpunit",
                        &[],
                    ));
                }
            }
        }
        Stack::Swift => {
            need("swift", "builds Swift packages")?;
            let scratch = b("swift-build");
            let cache = b("swift-cache");
            steps.push(Step::new(
                "Build",
                "swift",
                &["build", "--scratch-path", &scratch, "--cache-path", &cache],
            ));
            if has_dir("Tests") {
                steps.push(Step::new(
                    "Run the tests",
                    "swift",
                    &["test", "--scratch-path", &scratch, "--cache-path", &cache],
                ));
            }
        }
        Stack::Dart => {
            need("dart", "runs Dart")?;
            steps.push(Step::new("Get the packages", "dart", &["pub", "get"]));
            steps.push(Step::new("Analyze", "dart", &["analyze"]));
            if has_dir("test") {
                steps.push(Step::new("Run the tests", "dart", &["test"]));
            }
        }
        Stack::Flutter => {
            need("flutter", "builds Flutter apps")?;
            steps.push(Step::new("Get the packages", "flutter", &["pub", "get"]));
            steps.push(Step::new("Analyze", "flutter", &["analyze"]));
            if has_dir("test") {
                steps.push(Step::new("Run the tests", "flutter", &["test"]));
            }
        }
        Stack::Elixir => {
            need("mix", "builds Elixir projects")?;
            steps.push(Step::new(
                "Set up Hex",
                "mix",
                &["local.hex", "--force", "--if-missing"],
            ));
            steps.push(Step::new(
                "Set up rebar",
                "mix",
                &["local.rebar", "--force", "--if-missing"],
            ));
            steps.push(Step::new("Get the dependencies", "mix", &["deps.get"]));
            steps.push(Step::new("Compile", "mix", &["compile"]));
            if has_dir("test") {
                steps.push(Step::new("Run the tests", "mix", &["test"]));
            }
        }
        Stack::Deno => {
            need("deno", "runs Deno")?;
            let cfg = text("deno.json") + &text("deno.jsonc");
            if cfg.contains("\"test\"") {
                steps.push(Step::new(
                    "Run the tests (deno task test)",
                    "deno",
                    &["task", "test"],
                ));
            } else {
                steps.push(Step::new(
                    "Run the tests",
                    "deno",
                    &["test", "--allow-all", "--permit-no-files"],
                ));
            }
        }
        Stack::Bun => {
            need("bun", "runs Bun")?;
            steps.push(Step::new("Install the packages", "bun", &["install"]));
            let pkg = text("package.json");
            let v: serde_json::Value = serde_json::from_str(&pkg).unwrap_or_default();
            if v.get("scripts").and_then(|s| s.get("test")).is_some() {
                steps.push(Step::new(
                    "Run the tests (bun run test)",
                    "bun",
                    &["run", "test"],
                ));
            } else if !files_with(work, &["ts", "tsx", "js", "jsx", "mjs"])
                .iter()
                .filter(|f| !f.starts_with("node_modules/"))
                .any(|f| {
                    let n = f.rsplit('/').next().unwrap_or(f);
                    n.contains(".test.")
                        || n.contains("_test.")
                        || n.contains(".spec.")
                        || n.contains("_spec.")
                })
            {
                // No tests: building is the check.
                if v.get("scripts").and_then(|s| s.get("build")).is_some() {
                    steps.push(Step::new("Build (bun run build)", "bun", &["run", "build"]));
                }
            } else {
                steps.push(Step::new("Run the tests", "bun", &["test"]));
            }
        }
        Stack::Web => {
            builtin_web = true;
            let js = files_with(work, &["js", "mjs"]);
            if !js.is_empty() && proc::which("node").is_some() {
                steps.push(each_file(
                    "Check every JavaScript file reads",
                    "node --check",
                    &js,
                ));
            }
        }
        Stack::Shell => {
            let scripts = shell_scripts(work);
            if scripts.is_empty() {
                return Err(Skip {
                    summary: "Skipped: no shell scripts found".into(),
                    hint: None,
                });
            }
            need("bash", "checks shell scripts")?;
            steps.push(each_file(
                "Check every script reads (bash -n)",
                "bash -n",
                &scripts,
            ));
            if proc::which("shellcheck").is_some() {
                let mut args = vec!["-S".to_string(), "warning".to_string()];
                args.extend(scripts);
                steps.push(Step {
                    prog: "shellcheck".into(),
                    args,
                    label: "Look for problems (shellcheck)".into(),
                });
            }
        }
        _ => {
            return Err(Skip {
                summary: "Skipped: no built-in checks for this kind of project".into(),
                hint: None,
            })
        }
    }
    if steps.is_empty() && !builtin_web {
        return Err(Skip {
            summary: format!(
                "Skipped: nothing to build or test in this {} project",
                stack.name()
            ),
            hint: None,
        });
    }
    Ok(Plan {
        steps,
        env: Vec::new(),
        junit,
        builtin_web,
    })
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

    #[test]
    fn builds_run_in_a_copy() {
        let d = project(&[
            ("main.c", "int main(){}"),
            (".git/HEAD", "ref"),
            ("build/old.o", "x"),
            ("sub/a.txt", "a"),
        ]);
        let to = d.path().join("../copy-for-checks-test");
        copy_for_checks(d.path(), &to).unwrap();
        assert!(to.join("main.c").is_file());
        assert!(to.join("sub/a.txt").is_file());
        assert!(!to.join(".git").exists());
        assert!(!to.join("build").exists());
        let _ = std::fs::remove_dir_all(&to);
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
