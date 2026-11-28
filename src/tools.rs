// SPDX-License-Identifier: GPL-3.0-or-later
//! The tools the family's checks use, whether they're installed, and
//! installing missing ones with pacman through the desktop's own password
//! prompt (polkit), only when you click Install.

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
    let re = regex::Regex::new(r"\b(\d+\.\d+(?:\.\d+)?)\b").unwrap();
    re.captures(&text).map(|c| c[1].to_string())
}

/// Check every tool (runs programs: call it off the UI thread).
pub fn survey() -> Vec<ToolInfo> {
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

/// Install `packages` with pacman, asking for your password through the
/// desktop's prompt (pkexec). Nothing is installed without that approval.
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let tools = survey();
        let git = tools.iter().find(|t| t.name == "git").unwrap();
        assert!(git.version.is_some(), "git is installed wherever tests run");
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
