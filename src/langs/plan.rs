// SPDX-License-Identifier: GPL-3.0-or-later
//! What to run for each language, when a project has no GitHub workflow
//! StowLock can run. `plan` picks the language's function; each adds its
//! steps, or says which tool is missing.

use super::*;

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

/// A project being planned for: `work` is the copy the checks run in,
/// `build` a folder kept between checks for build output.
struct Project<'a> {
    work: &'a Path,
    build: &'a Path,
    stack: Stack,
    steps: Vec<Step>,
    junit: Vec<PathBuf>,
    builtin_web: bool,
}

/// The checks for a project of these languages. `work` is the copy they run
/// in; `build` a folder kept between checks for build output.
pub fn plan(work: &Path, stack: Stack, build: &Path) -> Result<Plan, Skip> {
    let mut p = Project {
        work,
        build,
        stack,
        steps: Vec::new(),
        junit: Vec::new(),
        builtin_web: false,
    };
    match stack {
        Stack::Java | Stack::Kotlin => p.java()?,
        Stack::Cpp => p.c_and_cpp()?,
        Stack::CSharp => p.dotnet()?,
        Stack::Ruby => p.ruby()?,
        Stack::Php => p.php()?,
        Stack::Swift => p.swift()?,
        Stack::Dart => p.dart()?,
        Stack::Flutter => p.flutter()?,
        Stack::Elixir => p.elixir()?,
        Stack::Deno => p.deno()?,
        Stack::Bun => p.bun()?,
        Stack::Web => p.website()?,
        Stack::Shell => p.shell()?,
        _ => return Err(skip("no built-in checks for this kind of project")),
    }
    if p.steps.is_empty() && !p.builtin_web {
        return Err(skip(&format!(
            "nothing to build or test in this {} project",
            stack.name()
        )));
    }
    Ok(Plan {
        steps: p.steps,
        junit: p.junit,
        builtin_web: p.builtin_web,
    })
}

fn skip(why: &str) -> Skip {
    Skip {
        summary: format!("Skipped: {why}"),
        hint: None,
    }
}

impl Project<'_> {
    fn has(&self, f: &str) -> bool {
        self.work.join(f).is_file()
    }

    fn has_dir(&self, f: &str) -> bool {
        self.work.join(f).is_dir()
    }

    fn text(&self, f: &str) -> String {
        std::fs::read_to_string(self.work.join(f)).unwrap_or_default()
    }

    /// Is it a file that can be run (./gradlew)?
    fn exe(&self, f: &str) -> bool {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(self.work.join(f)).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }

    /// A place for build output, outside the project.
    fn out(&self, name: &str) -> String {
        self.build.join(name).display().to_string()
    }

    /// Java and Kotlin: Maven, Gradle, or loose files.
    fn java(&mut self) -> Result<(), Skip> {
        let gradle = [
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
        ];
        if self.has("pom.xml") {
            self.maven()?;
        } else if gradle.iter().any(|g| self.has(g)) {
            self.gradle()?;
        } else if self.stack == Stack::Kotlin {
            self.kotlin_files()?;
        } else {
            self.java_files()?;
        }
        Ok(())
    }

    /// A Maven project, with its own mvnw when it has one.
    fn maven(&mut self) -> Result<(), Skip> {
        let mvn = if self.has("mvnw") && self.exe("mvnw") {
            "./mvnw"
        } else {
            need("mvn", "builds Maven projects")?;
            "mvn"
        };
        need("java", "runs Java")?;
        self.steps.push(Step::new(
            "Build and run the tests (Maven)",
            mvn,
            &["-B", "--no-transfer-progress", "test"],
        ));
        Ok(())
    }

    /// A Gradle project, with its own gradlew when it has one.
    fn gradle(&mut self) -> Result<(), Skip> {
        let gradle = if self.has("gradlew") && self.exe("gradlew") {
            "./gradlew"
        } else {
            need("gradle", "builds Gradle projects")?;
            "gradle"
        };
        need("java", "runs Java and Gradle")?;
        self.steps.push(Step::new(
            "Build and run the tests (Gradle)",
            gradle,
            &["test", "--no-daemon", "--console=plain"],
        ));
        self.junit.push("build/test-results".into());
        for sub in std::fs::read_dir(self.work).into_iter().flatten().flatten() {
            if sub.path().join("build.gradle").is_file()
                || sub.path().join("build.gradle.kts").is_file()
            {
                self.junit
                    .push(PathBuf::from(sub.file_name()).join("build/test-results"));
            }
        }
        Ok(())
    }

    /// Kotlin files with no build tool: do they compile?
    fn kotlin_files(&mut self) -> Result<(), Skip> {
        need("kotlinc", "compiles Kotlin")?;
        let files = files_with(self.work, &["kt"]);
        let out = self.out("kotlin-out.jar");
        let mut args = files.clone();
        args.extend(["-d".to_string(), out]);
        self.steps.push(Step {
            prog: "kotlinc".into(),
            args,
            label: "Compile the Kotlin files".into(),
        });
        Ok(())
    }

    /// Java files with no build tool: do they compile?
    fn java_files(&mut self) -> Result<(), Skip> {
        need("javac", "compiles Java")?;
        let files = files_with(self.work, &["java"]);
        let mut args = vec!["-d".to_string(), self.out("java-classes")];
        args.extend(files);
        self.steps.push(Step {
            prog: "javac".into(),
            args,
            label: "Compile the Java files".into(),
        });
        Ok(())
    }

    /// C and C++: CMake, Meson, Make, or loose files.
    fn c_and_cpp(&mut self) -> Result<(), Skip> {
        if self.has("CMakeLists.txt") {
            self.cmake()?;
        } else if self.has("meson.build") {
            self.meson()?;
        } else if self.has("Makefile") || self.has("makefile") || self.has("GNUmakefile") {
            self.make()?;
        } else {
            self.c_files()?;
        }
        Ok(())
    }

    /// A CMake project, built outside its folder.
    fn cmake(&mut self) -> Result<(), Skip> {
        need("cmake", "builds CMake projects")?;
        let dir = self.out("cmake-build");
        self.steps.push(Step::new(
            "Configure (CMake)",
            "cmake",
            &["-S", ".", "-B", &dir, "-DCMAKE_BUILD_TYPE=Debug"],
        ));
        self.steps.push(Step::new(
            "Build",
            "cmake",
            &["--build", &dir, "--parallel"],
        ));
        self.steps.push(Step::new(
            "Run the tests (CTest)",
            "ctest",
            &[
                "--test-dir",
                &dir,
                "--output-on-failure",
                "--no-tests=ignore",
            ],
        ));
        Ok(())
    }

    /// A Meson project, built outside its folder.
    fn meson(&mut self) -> Result<(), Skip> {
        need("meson", "builds Meson projects")?;
        let dir = self.out("meson-build");
        if self.build.join("meson-build").join("build.ninja").is_file() {
            self.steps.push(Step::new(
                "Configure (Meson)",
                "meson",
                &["setup", "--reconfigure", &dir],
            ));
        } else {
            self.steps
                .push(Step::new("Configure (Meson)", "meson", &["setup", &dir]));
        }
        self.steps
            .push(Step::new("Build", "meson", &["compile", "-C", &dir]));
        self.steps.push(Step::new(
            "Run the tests",
            "meson",
            &["test", "-C", &dir, "--print-errorlogs"],
        ));
        Ok(())
    }

    /// A Makefile: make, then its test or check target.
    fn make(&mut self) -> Result<(), Skip> {
        need("make", "builds Makefile projects")?;
        let mk = self.text("Makefile") + &self.text("makefile") + &self.text("GNUmakefile");
        let target = |t: &str| mk.lines().any(|l| l.starts_with(&format!("{t}:")));
        self.steps.push(Step::new("Build (make)", "make", &[]));
        if target("test") {
            self.steps
                .push(Step::new("Run the tests (make test)", "make", &["test"]));
        } else if target("check") {
            self.steps
                .push(Step::new("Run the tests (make check)", "make", &["check"]));
        }
        Ok(())
    }

    /// C and C++ files with no build tool.
    fn c_files(&mut self) -> Result<(), Skip> {
        // Loose source files: check each compiles.
        let c = files_with(self.work, &["c"]);
        let cpp = files_with(self.work, &["cpp", "cc", "cxx"]);
        if !c.is_empty() {
            need("gcc", "compiles C")?;
            self.steps.push(each_file(
                "Compile each C file",
                "gcc -fsyntax-only -Wall",
                &c,
            ));
        }
        if !cpp.is_empty() {
            need("g++", "compiles C++")?;
            self.steps.push(each_file(
                "Compile each C++ file",
                "g++ -fsyntax-only -Wall",
                &cpp,
            ));
        }
        Ok(())
    }

    /// C# and the other .NET languages.
    fn dotnet(&mut self) -> Result<(), Skip> {
        need("dotnet", "builds .NET projects")?;
        let projects = files_with(self.work, &["csproj", "fsproj", "vbproj"]);
        let tests = projects.iter().any(|p| {
            let t = self.text(p);
            t.contains("Microsoft.NET.Test.Sdk")
                || t.contains("xunit")
                || t.contains("NUnit")
                || t.contains("MSTest")
        });
        if tests {
            self.steps.push(Step::new(
                "Build and run the tests",
                "dotnet",
                &["test", "--nologo"],
            ));
        } else {
            self.steps
                .push(Step::new("Build", "dotnet", &["build", "--nologo"]));
        }
        Ok(())
    }

    /// Ruby: every file reads, its gems, then RSpec, Rake or plain tests.
    fn ruby(&mut self) -> Result<(), Skip> {
        need("ruby", "runs Ruby")?;
        let files = files_with(self.work, &["rb", "rake", "gemspec"]);
        if !files.is_empty() {
            let mut args = vec![
                "-e".to_string(),
                "ARGV.each { |f| RubyVM::InstructionSequence.compile_file(f) }".to_string(),
            ];
            args.extend(files);
            self.steps.push(Step {
                prog: "ruby".into(),
                args,
                label: "Check every Ruby file reads".into(),
            });
        }
        let gemfile = self.has("Gemfile");
        if gemfile {
            need("bundle", "installs a Ruby project's gems")?;
            self.steps
                .push(Step::new("Install the gems", "bundle", &["install"]));
        }
        let lock = self.text("Gemfile.lock") + &self.text("Gemfile");
        let rake_test = self.text("Rakefile").contains("TestTask")
            || self.text("Rakefile").contains("task :test")
            || self.text("Rakefile").contains("task(:test");
        let run = |args: &[&str]| -> Step {
            if gemfile {
                let mut a = vec!["exec"];
                a.extend_from_slice(args);
                Step::new("Run the tests", "bundle", &a)
            } else {
                Step::new("Run the tests", args[0], &args[1..])
            }
        };
        if self.has_dir("spec") && lock.contains("rspec") {
            self.steps.push(run(&["rspec"]));
        } else if rake_test {
            self.steps.push(run(&["rake", "test"]));
        } else if self.has_dir("test") {
            let tests: Vec<String> = files_with(&self.work.join("test"), &["rb"])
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
                self.steps.push(s);
            }
        }
        Ok(())
    }

    /// PHP: every file reads, its packages, then its tests.
    fn php(&mut self) -> Result<(), Skip> {
        need("php", "runs PHP")?;
        let files = files_with(self.work, &["php"]);
        if !files.is_empty() {
            self.steps.push(each_file(
                "Check every PHP file reads (php -l)",
                "php -l",
                &files,
            ));
        }
        if self.has("composer.json") {
            need("composer", "installs a PHP project's packages")?;
            self.steps.push(Step::new(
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
                serde_json::from_str(&self.text("composer.json")).unwrap_or_default();
            if v.get("scripts").and_then(|s| s.get("test")).is_some() {
                self.steps.push(Step::new(
                    "Run the tests (composer test)",
                    "composer",
                    &["test"],
                ));
            } else if self.text("composer.json").contains("pestphp/pest") {
                self.steps
                    .push(Step::new("Run the tests (Pest)", "vendor/bin/pest", &[]));
            } else if self.text("composer.json").contains("phpunit/phpunit") {
                self.steps.push(Step::new(
                    "Run the tests (PHPUnit)",
                    "vendor/bin/phpunit",
                    &[],
                ));
            }
        }
        Ok(())
    }

    /// A Swift package.
    fn swift(&mut self) -> Result<(), Skip> {
        need("swift", "builds Swift packages")?;
        let scratch = self.out("swift-build");
        let cache = self.out("swift-cache");
        self.steps.push(Step::new(
            "Build",
            "swift",
            &["build", "--scratch-path", &scratch, "--cache-path", &cache],
        ));
        if self.has_dir("Tests") {
            self.steps.push(Step::new(
                "Run the tests",
                "swift",
                &["test", "--scratch-path", &scratch, "--cache-path", &cache],
            ));
        }
        Ok(())
    }

    /// A Dart package.
    fn dart(&mut self) -> Result<(), Skip> {
        need("dart", "runs Dart")?;
        self.steps
            .push(Step::new("Get the packages", "dart", &["pub", "get"]));
        self.steps.push(Step::new("Analyze", "dart", &["analyze"]));
        if self.has_dir("test") {
            self.steps
                .push(Step::new("Run the tests", "dart", &["test"]));
        }
        Ok(())
    }

    /// A Flutter app.
    fn flutter(&mut self) -> Result<(), Skip> {
        need("flutter", "builds Flutter apps")?;
        self.steps
            .push(Step::new("Get the packages", "flutter", &["pub", "get"]));
        self.steps
            .push(Step::new("Analyze", "flutter", &["analyze"]));
        if self.has_dir("test") {
            self.steps
                .push(Step::new("Run the tests", "flutter", &["test"]));
        }
        Ok(())
    }

    /// An Elixir project.
    fn elixir(&mut self) -> Result<(), Skip> {
        need("mix", "builds Elixir projects")?;
        self.steps.push(Step::new(
            "Set up Hex",
            "mix",
            &["local.hex", "--force", "--if-missing"],
        ));
        self.steps.push(Step::new(
            "Set up rebar",
            "mix",
            &["local.rebar", "--force", "--if-missing"],
        ));
        self.steps
            .push(Step::new("Get the dependencies", "mix", &["deps.get"]));
        self.steps.push(Step::new("Compile", "mix", &["compile"]));
        if self.has_dir("test") {
            self.steps
                .push(Step::new("Run the tests", "mix", &["test"]));
        }
        Ok(())
    }

    /// A Deno project.
    fn deno(&mut self) -> Result<(), Skip> {
        need("deno", "runs Deno")?;
        let cfg = self.text("deno.json") + &self.text("deno.jsonc");
        if cfg.contains("\"test\"") {
            self.steps.push(Step::new(
                "Run the tests (deno task test)",
                "deno",
                &["task", "test"],
            ));
        } else {
            self.steps.push(Step::new(
                "Run the tests",
                "deno",
                &["test", "--allow-all", "--permit-no-files"],
            ));
        }
        Ok(())
    }

    /// A Bun project: its test script, its tests, or its build.
    fn bun(&mut self) -> Result<(), Skip> {
        need("bun", "runs Bun")?;
        self.steps
            .push(Step::new("Install the packages", "bun", &["install"]));
        let pkg = self.text("package.json");
        let v: serde_json::Value = serde_json::from_str(&pkg).unwrap_or_default();
        if v.get("scripts").and_then(|s| s.get("test")).is_some() {
            self.steps.push(Step::new(
                "Run the tests (bun run test)",
                "bun",
                &["run", "test"],
            ));
        } else if !files_with(self.work, &["ts", "tsx", "js", "jsx", "mjs"])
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
                self.steps
                    .push(Step::new("Build (bun run build)", "bun", &["run", "build"]));
            }
        } else {
            self.steps
                .push(Step::new("Run the tests", "bun", &["test"]));
        }
        Ok(())
    }

    /// A plain website: StowLock checks its links itself.
    fn website(&mut self) -> Result<(), Skip> {
        self.builtin_web = true;
        let js = files_with(self.work, &["js", "mjs"]);
        if !js.is_empty() && proc::which("node").is_some() {
            self.steps.push(each_file(
                "Check every JavaScript file reads",
                "node --check",
                &js,
            ));
        }
        Ok(())
    }

    /// Shell scripts: every one reads, then shellcheck when it's installed.
    fn shell(&mut self) -> Result<(), Skip> {
        let scripts = shell_scripts(self.work);
        if scripts.is_empty() {
            return Err(skip("no shell scripts found"));
        }
        need("bash", "checks shell scripts")?;
        self.steps.push(each_file(
            "Check every script reads (bash -n)",
            "bash -n",
            &scripts,
        ));
        if proc::which("shellcheck").is_some() {
            let mut args = vec!["-S".to_string(), "warning".to_string()];
            args.extend(scripts);
            self.steps.push(Step {
                prog: "shellcheck".into(),
                args,
                label: "Look for problems (shellcheck)".into(),
            });
        }
        Ok(())
    }
}
