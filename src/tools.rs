// SPDX-License-Identifier: GPL-3.0-or-later
//! The tools the family's checks use, whether they're installed, and
//! installing missing ones with pacman through the desktop's own password
//! prompt (polkit), only when you click Install.

use crate::detect::Stack;
use crate::logbook::Logger;
use crate::proc::{self, Opts};
use crate::util::Res;

#[derive(Debug, Clone, PartialEq)]
pub struct ToolInfo {
    pub name: &'static str,
    /// The Arch package that provides it ("" when the fix isn't a package).
    pub package: &'static str,
    pub why: &'static str,
    /// The installed version, or None when it's missing.
    pub version: Option<String>,
    /// A fix that isn't a package install (rustup without a Rust chosen).
    pub other_fix: Option<&'static str>,
}

fn version_of(program: &str, args: &[&str]) -> Option<String> {
    proc::which(program)?;
    let o = proc::run(program, args, &Opts::default_timeout().with_timeout(15));
    if !o.ok() {
        return None;
    }
    let text = o.combined();
    let re = crate::re!(r"\b(\d+\.\d+(?:\.\d+)?)\b");
    re.captures(&text).map(|c| c[1].to_string())
}

/// The main program each kind of project's checks need: (stack, shown name,
/// program, version args, Arch package or "" when it's from the AUR, the
/// AUR command, why).
type LangTool = (
    Stack,
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
    Option<&'static str>,
    &'static str,
);
const LANG_TOOLS: [LangTool; 17] = [
    (
        Stack::Node,
        "Node.js",
        "node",
        &["--version"],
        "nodejs",
        None,
        "checks Node projects",
    ),
    (
        Stack::Python,
        "Python",
        "python3",
        &["--version"],
        "python",
        None,
        "checks Python projects",
    ),
    (
        Stack::Go,
        "Go",
        "go",
        &["version"],
        "go",
        None,
        "checks Go projects",
    ),
    (
        Stack::Java,
        "Java (JDK)",
        "javac",
        &["-version"],
        "jdk-openjdk",
        None,
        "builds and tests Java projects",
    ),
    (
        Stack::Kotlin,
        "Java (JDK)",
        "javac",
        &["-version"],
        "jdk-openjdk",
        None,
        "builds and tests Kotlin projects with Gradle",
    ),
    (
        Stack::Cpp,
        "C/C++ compiler (gcc)",
        "gcc",
        &["--version"],
        "gcc",
        None,
        "builds C and C++ projects",
    ),
    (
        Stack::Cpp,
        "CMake",
        "cmake",
        &["--version"],
        "cmake",
        None,
        "builds CMake projects",
    ),
    (
        Stack::CSharp,
        ".NET SDK",
        "dotnet",
        &["--version"],
        "dotnet-sdk",
        None,
        "builds and tests C# projects",
    ),
    (
        Stack::Ruby,
        "Ruby",
        "ruby",
        &["--version"],
        "ruby",
        None,
        "checks Ruby projects",
    ),
    (
        Stack::Php,
        "PHP",
        "php",
        &["--version"],
        "php",
        None,
        "checks PHP projects",
    ),
    (
        Stack::Php,
        "Composer",
        "composer",
        &["--version"],
        "composer",
        None,
        "installs PHP packages and runs their tests",
    ),
    (
        Stack::Swift,
        "Swift",
        "swift",
        &["--version"],
        "",
        Some("paru -S swift-bin"),
        "builds and tests Swift packages",
    ),
    (
        Stack::Dart,
        "Dart",
        "dart",
        &["--version"],
        "dart",
        None,
        "checks Dart projects",
    ),
    (
        Stack::Flutter,
        "Flutter",
        "flutter",
        &["--version"],
        "",
        Some("paru -S flutter-bin"),
        "checks Flutter apps",
    ),
    (
        Stack::Elixir,
        "Elixir",
        "mix",
        &["--version"],
        "elixir",
        None,
        "builds and tests Elixir projects",
    ),
    (
        Stack::Deno,
        "Deno",
        "deno",
        &["--version"],
        "deno",
        None,
        "checks Deno projects",
    ),
    (
        Stack::Bun,
        "Bun",
        "bun",
        &["--version"],
        "",
        Some("paru -S bun-bin"),
        "checks Bun projects",
    ),
];

/// Check every tool (runs programs: call it off the UI thread), with the
/// language tools for the kinds of projects you have (`stacks`).
pub fn survey(stacks: &[Stack]) -> Vec<ToolInfo> {
    let mut out = Vec::new();
    // Rust: through rustup, so each project's Rust version is followed.
    let rustup = proc::which("rustup").is_some();
    let rustc = version_of("rustc", &["--version"]);
    out.push(ToolInfo {
        name: "Rust (rustup)",
        package: "rustup",
        why: "builds and checks Rust projects",
        version: if rustup { rustc.clone() } else { None },
        other_fix: (rustup && rustc.is_none()).then_some("rustup default stable"),
    });
    for (name, program, args, package, why) in [
        (
            "shellcheck",
            "shellcheck",
            &["--version"][..],
            "shellcheck",
            "checks shell scripts",
        ),
        (
            "cargo-audit",
            "cargo",
            &["audit", "--version"][..],
            "cargo-audit",
            "checks Rust dependencies for known security problems",
        ),
        (
            "cargo-deny",
            "cargo",
            &["deny", "--version"][..],
            "cargo-deny",
            "checks Rust dependencies' licences and sources",
        ),
        (
            "bubblewrap",
            "bwrap",
            &["--version"][..],
            "bubblewrap",
            "sandboxed checks",
        ),
        (
            "minisign",
            "minisign",
            &["-v"][..],
            "minisign",
            "the signing dry run",
        ),
        ("git", "git", &["--version"][..], "git", "everything"),
        (
            "gh",
            "gh",
            &["--version"][..],
            "github-cli",
            "GitHub sign-in, repos and releases",
        ),
    ] {
        out.push(ToolInfo {
            name,
            package,
            why,
            version: version_of(program, args),
            other_fix: None,
        });
    }
    // The languages of your projects, in a fixed order, each tool once.
    for stack in Stack::ALL {
        if !stacks.contains(&stack) {
            continue;
        }
        for (_, name, program, args, package, aur, why) in
            LANG_TOOLS.iter().filter(|t| t.0 == stack)
        {
            if out.iter().any(|t: &ToolInfo| t.name == *name) {
                continue;
            }
            out.push(ToolInfo {
                name,
                package,
                why,
                version: version_of(program, args),
                other_fix: *aur,
            });
        }
    }
    // DejaVu: the fonts GitHub's machine has, for "Only GitHub's fonts".
    let dejavu = std::path::Path::new("/usr/share/fonts");
    out.push(ToolInfo {
        name: "DejaVu fonts",
        package: "ttf-dejavu",
        why: "checks with only the fonts GitHub's machine has",
        version: crate::preflight::has_dejavu(dejavu).then(|| "installed".to_string()),
        other_fix: None,
    });
    out
}

/// The packages to install for everything that's missing.
pub fn missing_packages(tools: &[ToolInfo]) -> Vec<String> {
    tools
        .iter()
        .filter(|t| t.version.is_none() && t.other_fix.is_none() && !t.package.is_empty())
        .map(|t| t.package.to_string())
        .collect()
}

/// The command to install them by hand (shown when there's no password prompt).
pub fn pacman_command(packages: &[String]) -> String {
    format!("sudo pacman -S --needed {}", packages.join(" "))
}

fn valid_package(p: &str) -> bool {
    !p.is_empty()
        && !p.starts_with('-')
        && p.chars()
            .all(|c| c.is_ascii_alphanumeric() || "@._+-".contains(c))
}

/// A Python tool's pip package, for the tools StowLock can install for checks.
pub fn python_tool(command: &str) -> Option<&'static str> {
    const PY: [(&str, &str); 14] = [
        ("pytest", "pytest"),
        ("ruff", "ruff"),
        ("black", "black"),
        ("mypy", "mypy"),
        ("flake8", "flake8"),
        ("pylint", "pylint"),
        ("tox", "tox"),
        ("isort", "isort"),
        ("pyright", "pyright"),
        ("bandit", "bandit"),
        ("coverage", "coverage"),
        ("pre-commit", "pre-commit"),
        ("shellcheck", "shellcheck-py"),
        ("yamllint", "yamllint"),
    ];
    PY.iter().find(|(c, _)| *c == command).map(|(_, p)| *p)
}

/// A Node tool's npm package.
pub fn node_tool(command: &str) -> Option<&'static str> {
    const NODE: [(&str, &str); 9] = [
        ("eslint", "eslint"),
        ("prettier", "prettier"),
        ("tsc", "typescript"),
        ("jest", "jest"),
        ("vitest", "vitest"),
        ("mocha", "mocha"),
        ("markdownlint", "markdownlint-cli"),
        ("stylelint", "stylelint"),
        ("htmlhint", "htmlhint"),
    ];
    NODE.iter().find(|(c, _)| *c == command).map(|(_, p)| *p)
}

/// Install Python or Node tools for checks, into StowLock's own tools
/// folder (`tools`, on the checks' PATH): a Python environment of its own,
/// or a Node prefix. Nothing system-wide, no password. `hint` is
/// "pip install …" or "npm install -g …".
pub fn install_for_checks(hint: &str, tools: &std::path::Path, log: &Logger) -> Res<String> {
    let (kind, pkgs): (&str, Vec<String>) = if let Some(r) = hint.strip_prefix("pip install ") {
        ("pip", r.split_whitespace().map(String::from).collect())
    } else if let Some(r) = hint.strip_prefix("npm install -g ") {
        ("npm", r.split_whitespace().map(String::from).collect())
    } else {
        return Err("StowLock can only install Python and Node tools this way.".into());
    };
    if pkgs.is_empty() || pkgs.iter().any(|p| !valid_package(p)) {
        return Err("That isn't a package name, so nothing was installed.".into());
    }
    let bin = tools.join("bin");
    std::fs::create_dir_all(&bin).map_err(|e| format!("couldn't make the tools folder: {e}"))?;
    let quick = Opts::default_timeout().with_timeout(900);
    let from: std::path::PathBuf = if kind == "pip" {
        let venv = tools.join("python");
        if !venv.join("bin").join("python").exists() {
            let v = venv.display().to_string();
            let o = proc::run("python3", &["-m", "venv", &v], &quick);
            log.command("tools", &o);
            if !o.ok() {
                return Err(
                    "Python couldn't make an environment for the tools (is python installed?)."
                        .into(),
                );
            }
        }
        let pip = venv.join("bin").join("pip").display().to_string();
        let mut args = vec!["install", "--disable-pip-version-check"];
        args.extend(pkgs.iter().map(String::as_str));
        let o = proc::run(&pip, &args, &quick);
        log.command("tools", &o);
        if !o.ok() {
            return Err(format!(
                "pip couldn't install {}: {}",
                pkgs.join(", "),
                o.combined().lines().last().unwrap_or("").trim()
            ));
        }
        venv.join("bin")
    } else {
        if proc::which("npm").is_none() {
            return Err("npm isn't installed (sudo pacman -S npm).".into());
        }
        let prefix = tools.join("node");
        let p = prefix.display().to_string();
        let mut args = vec!["install", "--prefix", p.as_str(), "--no-fund", "--no-audit"];
        args.extend(pkgs.iter().map(String::as_str));
        let o = proc::run("npm", &args, &quick);
        log.command("tools", &o);
        if !o.ok() {
            return Err(format!(
                "npm couldn't install {}: {}",
                pkgs.join(", "),
                o.combined().lines().last().unwrap_or("").trim()
            ));
        }
        prefix.join("node_modules").join(".bin")
    };
    // The new commands, linked into the folder the checks look in.
    let mut linked = 0;
    for e in std::fs::read_dir(&from).into_iter().flatten().flatten() {
        let name = e.file_name();
        let n = name.to_string_lossy();
        if n.starts_with("python")
            || n.starts_with("pip")
            || n.starts_with("activate")
            || n == "Activate.ps1"
        {
            continue;
        }
        let link = bin.join(&name);
        let _ = std::fs::remove_file(&link);
        if std::os::unix::fs::symlink(e.path(), &link).is_ok() {
            linked += 1;
        }
    }
    log.info(
        "tools",
        &format!(
            "Installed {} for checks ({linked} commands)",
            pkgs.join(", ")
        ),
    );
    Ok(format!("Installed {} for checks", pkgs.join(", ")))
}

/// actionlint, the GitHub Actions workflow checker some projects' checks
/// run: StowLock fetches this version itself into its tools folder when a
/// project needs it and it isn't installed (no password, nothing
/// system-wide).
pub const ACTIONLINT_VERSION: &str = "1.7.12";

/// Does the project's checks use actionlint? (Its workflows or scripts name
/// it.)
pub fn project_uses_actionlint(dir: &std::path::Path) -> bool {
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    for sub in [".github/workflows", "scripts", "."] {
        for e in std::fs::read_dir(dir.join(sub))
            .into_iter()
            .flatten()
            .flatten()
        {
            let p = e.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let wanted = name.ends_with(".yml")
                || name.ends_with(".yaml")
                || name.ends_with(".sh")
                || name == "Makefile"
                || name == "justfile";
            if p.is_file() && wanted {
                files.push(p);
            }
        }
    }
    files.iter().any(|f| {
        std::fs::metadata(f).is_ok_and(|m| m.len() < 1_000_000)
            && std::fs::read_to_string(f).is_ok_and(|t| t.contains("actionlint"))
    })
}

/// Fetch actionlint into `tools/bin`, checked against its release's
/// published checksums. Downloads from actionlint's GitHub releases.
pub fn fetch_actionlint(tools: &std::path::Path, log: &Logger) -> Res<std::path::PathBuf> {
    fetch_actionlint_with(tools, log, &|url: &str, out: &std::path::Path| {
        crate::net::download(url, out, 300).map(|_| ())
    })
}

/// `fetch_actionlint`, with the downloading passed in (for tests).
pub fn fetch_actionlint_with(
    tools: &std::path::Path,
    log: &Logger,
    download: &dyn Fn(&str, &std::path::Path) -> Res<()>,
) -> Res<std::path::PathBuf> {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => {
            return Err(format!(
                "actionlint has no download for this computer ({other})."
            ))
        }
    };
    let v = ACTIONLINT_VERSION;
    let base = format!("https://github.com/rhysd/actionlint/releases/download/v{v}");
    let tarball = format!("actionlint_{v}_linux_{arch}.tar.gz");
    let sums = format!("actionlint_{v}_checksums.txt");
    let tmp = tools.join("download-actionlint");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| format!("couldn't make the tools folder: {e}"))?;
    let result = (|| {
        download(&format!("{base}/{tarball}"), &tmp.join(&tarball))?;
        download(&format!("{base}/{sums}"), &tmp.join(&sums))?;
        // The checksum the release publishes for this file.
        let list = std::fs::read_to_string(tmp.join(&sums)).unwrap_or_default();
        let line = list
            .lines()
            .find(|l| l.split_whitespace().nth(1) == Some(tarball.as_str()))
            .ok_or("actionlint's checksums don't list this download, so it wasn't used.")?;
        crate::updater::verify_checksum(&tmp.join(&tarball), line)?;
        if let Err(e) = untar_one(&tmp.join(&tarball), "actionlint", &tmp) {
            return Err(format!(
                "couldn't unpack actionlint: {}",
                e.lines().last().unwrap_or("").trim()
            ));
        }
        let bin = tools.join("bin");
        std::fs::create_dir_all(&bin)
            .map_err(|e| format!("couldn't make the tools folder: {e}"))?;
        let dest = bin.join("actionlint");
        std::fs::rename(tmp.join("actionlint"), &dest)
            .or_else(|_| std::fs::copy(tmp.join("actionlint"), &dest).map(|_| ()))
            .map_err(|e| format!("couldn't put actionlint in the tools folder: {e}"))?;
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
        Ok(dest)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    match &result {
        Ok(_) => log.info(
            "tools",
            &format!("Fetched actionlint {v} for checks (checksum matched)"),
        ),
        Err(e) => log.warn("tools", &format!("Couldn't fetch actionlint: {e}")),
    }
    result
}

/// Install `packages` with pacman, asking for your password through the
/// desktop's prompt (pkexec). Nothing is installed without that approval.
/// Each name is checked first, and they go to pacman as separate arguments
/// (no shell), so a name can't run anything else.
pub fn install(packages: &[String], log: &Logger) -> Res<String> {
    if packages.is_empty() {
        return Ok("Nothing to install".into());
    }
    if let Some(bad) = packages.iter().find(|p| !valid_package(p)) {
        return Err(format!(
            "\"{bad}\" isn't a package name, so nothing was installed."
        ));
    }
    if proc::which("pkexec").is_none() {
        return Err(format!(
            "This computer has no password prompt for apps (polkit). Install them in a terminal instead:\n{}",
            pacman_command(packages)
        ));
    }
    let mut args = vec!["pacman", "-S", "--needed", "--noconfirm"];
    args.extend(packages.iter().map(String::as_str));
    log.info(
        "tools",
        &format!("Installing with pacman: {}", packages.join(" ")),
    );
    let o = proc::run("pkexec", &args, &Opts::default_timeout().with_timeout(900));
    log.command("tools", &o);
    match o.code {
        Some(0) => Ok(format!("Installed {}", packages.join(", "))),
        // pkexec: 126 = you closed the password prompt, 127 = not allowed.
        Some(126) | Some(127) => Err("The install was cancelled at the password prompt.".into()),
        _ => Err(format!(
            "pacman couldn't install {}: {}",
            packages.join(", "),
            o.combined().lines().last().unwrap_or("").trim()
        )),
    }
}

/// Take one file (`name`, at the top) out of a .tar.gz into `dest`: no tar
/// program needed. Nothing else in the archive is written.
fn untar_one(archive: &std::path::Path, name: &str, dest: &std::path::Path) -> Result<(), String> {
    use std::path::Path;
    let f = std::fs::File::open(archive).map_err(|e| format!("couldn't open the download: {e}"))?;
    let mut a = tar::Archive::new(flate2::read::GzDecoder::new(f));
    for entry in a.entries().map_err(|e| format!("not a .tar.gz: {e}"))? {
        let mut entry = entry.map_err(|e| format!("a broken entry: {e}"))?;
        let path = entry
            .path()
            .map_err(|e| format!("a bad name: {e}"))?
            .into_owned();
        if path == Path::new(name) || path == Path::new(".").join(name) {
            let out = dest.join(name);
            entry
                .unpack(&out)
                .map_err(|e| format!("couldn't write {}: {e}", out.display()))?;
            return Ok(());
        }
    }
    Err(format!("{name} isn't in the download"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in release: a tarball holding an `actionlint` script, and
    /// its checksums file (right, or `bad`).
    fn fake_release(dir: &std::path::Path, bad: bool) -> (std::path::PathBuf, std::path::PathBuf) {
        let arch = if std::env::consts::ARCH == "aarch64" {
            "arm64"
        } else {
            "amd64"
        };
        let v = ACTIONLINT_VERSION;
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("actionlint"), "#!/bin/sh\necho 1.7.12\n").unwrap();
        let tarball = dir.join(format!("actionlint_{v}_linux_{arch}.tar.gz"));
        {
            let gz = flate2::write::GzEncoder::new(
                std::fs::File::create(&tarball).unwrap(),
                flate2::Compression::default(),
            );
            let mut b = tar::Builder::new(gz);
            b.append_path_with_name(src.join("actionlint"), "actionlint")
                .unwrap();
            b.into_inner().unwrap().finish().unwrap();
        }
        let sum = if bad {
            "0".repeat(64)
        } else {
            crate::updater::sha256_hex(&tarball).unwrap()
        };
        let sums = dir.join(format!("actionlint_{v}_checksums.txt"));
        std::fs::write(
            &sums,
            format!(
                "{sum}  {}\n{}  other.tar.gz\n",
                tarball.file_name().unwrap().to_string_lossy(),
                "1".repeat(64)
            ),
        )
        .unwrap();
        (tarball, sums)
    }

    #[test]
    fn actionlint_is_fetched_and_checked() {
        let d = tempfile::tempdir().unwrap();
        let (tarball, sums) = fake_release(d.path(), false);
        let tools = d.path().join("tools");
        let log = Logger::new(None);
        let serve = |url: &str, out: &std::path::Path| -> Res<()> {
            assert!(url.starts_with("https://github.com/rhysd/actionlint/releases/download/v"));
            let from = if url.ends_with("checksums.txt") {
                &sums
            } else {
                &tarball
            };
            std::fs::copy(from, out)
                .map(|_| ())
                .map_err(|e| e.to_string())
        };
        let bin = fetch_actionlint_with(&tools, &log, &serve).unwrap();
        assert_eq!(bin, tools.join("bin/actionlint"));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&bin).unwrap().permissions().mode() & 0o111,
            0o111
        );
        assert!(
            !tools.join("download-actionlint").exists(),
            "the download is cleared"
        );
    }

    #[test]
    fn a_download_that_doesnt_match_its_checksum_isnt_used() {
        let d = tempfile::tempdir().unwrap();
        let (tarball, sums) = fake_release(d.path(), true);
        let tools = d.path().join("tools");
        let log = Logger::new(None);
        let serve = |url: &str, out: &std::path::Path| -> Res<()> {
            let from = if url.ends_with("checksums.txt") {
                &sums
            } else {
                &tarball
            };
            std::fs::copy(from, out)
                .map(|_| ())
                .map_err(|e| e.to_string())
        };
        let e = fetch_actionlint_with(&tools, &log, &serve).unwrap_err();
        assert!(e.contains("checksum"), "{e}");
        assert!(!tools.join("bin/actionlint").exists());
        // Offline: says so, nothing installed.
        let offline =
            |_: &str, _: &std::path::Path| -> Res<()> { Err("Could not resolve host".into()) };
        assert!(fetch_actionlint_with(&tools, &log, &offline).is_err());
        assert!(!tools.join("bin/actionlint").exists());
    }

    #[test]
    fn projects_that_use_actionlint_are_noticed() {
        let d = tempfile::tempdir().unwrap();
        assert!(!project_uses_actionlint(d.path()));
        std::fs::create_dir_all(d.path().join("scripts")).unwrap();
        std::fs::write(
            d.path().join("scripts/check.sh"),
            "need actionlint shellcheck\n",
        )
        .unwrap();
        assert!(project_uses_actionlint(d.path()));
    }

    fn tool(name: &'static str, package: &'static str, version: Option<&str>) -> ToolInfo {
        ToolInfo {
            name,
            package,
            why: "",
            version: version.map(String::from),
            other_fix: None,
        }
    }

    #[test]
    fn lists_only_what_is_missing() {
        let tools = vec![
            tool("shellcheck", "shellcheck", Some("0.11.0")),
            tool("cargo-audit", "cargo-audit", None),
            tool("cargo-deny", "cargo-deny", None),
        ];
        assert_eq!(missing_packages(&tools), ["cargo-audit", "cargo-deny"]);
        assert_eq!(
            pacman_command(&missing_packages(&tools)),
            "sudo pacman -S --needed cargo-audit cargo-deny"
        );
        // rustup without a Rust chosen is fixed with a command, not a package.
        let mut r = tool("Rust (rustup)", "rustup", None);
        r.other_fix = Some("rustup default stable");
        assert!(missing_packages(&[r]).is_empty());
    }

    #[test]
    fn refuses_anything_that_isnt_a_package_name() {
        let log = Logger::new(None);
        for bad in ["--overwrite=*", "a;rm -rf /", "x y", ""] {
            assert!(install(&[bad.to_string()], &log).is_err(), "{bad}");
        }
        assert!(valid_package("python-pipx") && valid_package("lib32-glibc"));
    }

    #[test]
    fn survey_finds_the_tools_this_computer_has() {
        let tools = survey(&[]);
        let git = tools.iter().find(|t| t.name == "git").unwrap();
        assert!(git.version.is_some(), "git is installed wherever tests run");
    }

    #[test]
    fn language_tools_follow_your_projects() {
        let names = |t: &[ToolInfo]| t.iter().map(|x| x.name).collect::<Vec<_>>();
        assert!(!names(&survey(&[])).contains(&"PHP"));
        let t = survey(&[Stack::Php, Stack::Java, Stack::Kotlin, Stack::Bun]);
        let n = names(&t);
        assert!(n.contains(&"PHP") && n.contains(&"Composer") && n.contains(&"Bun"));
        // Java and Kotlin share the JDK: listed once.
        assert_eq!(n.iter().filter(|x| **x == "Java (JDK)").count(), 1);
        // AUR tools aren't offered to pacman; the command is shown instead.
        let bun = t.iter().find(|x| x.name == "Bun").unwrap();
        assert!(bun.package.is_empty());
        if bun.version.is_none() {
            assert_eq!(bun.other_fix, Some("paru -S bun-bin"));
        }
        // Every language with built-in checks has its tool listed.
        for s in Stack::ALL {
            if !matches!(s, Stack::Rust | Stack::Web | Stack::Shell | Stack::Other) {
                assert!(LANG_TOOLS.iter().any(|t| t.0 == s), "{s:?}");
            }
        }
    }

    #[test]
    fn python_and_node_tools_are_known() {
        assert_eq!(python_tool("pytest"), Some("pytest"));
        assert_eq!(python_tool("shellcheck"), Some("shellcheck-py"));
        assert_eq!(node_tool("tsc"), Some("typescript"));
        assert_eq!(python_tool("cargo"), None);
        let log = Logger::new(None);
        let d = tempfile::tempdir().unwrap();
        assert!(install_for_checks("sudo pacman -S x", d.path(), &log).is_err());
        assert!(install_for_checks("pip install -e", d.path(), &log).is_err());
    }
}
