// SPDX-License-Identifier: GPL-3.0-or-later
//! Tools a check needed and didn't find: which, and how to install them.

use super::*;

/// The package names in a `sudo pacman -S --needed …` command.
pub fn pacman_packages(cmd: &str) -> Vec<String> {
    cmd.split_whitespace()
        .skip_while(|w| !w.starts_with("-S"))
        .skip(1)
        .filter(|w| !w.starts_with('-'))
        .filter(|w| {
            w.chars()
                .all(|c| c.is_ascii_alphanumeric() || "@._+-".contains(c))
        })
        .map(|w| w.to_string())
        .collect()
}

/// The `sudo pacman -S …` command a check script suggests, if any.
pub(super) fn pacman_line(output: &str) -> Option<String> {
    output.lines().find_map(|l| {
        let i = l.find("sudo pacman -S")?;
        let cmd = l[i..].trim().trim_end_matches(['.', ')', '`']);
        Some(cmd.to_string())
    })
}

/// Did the step stop because something isn't installed? Only a "not
/// installed" line among the last lines before it ended counts, and never a
/// heading: a project printing "== Tests (the Rust engine is not installed)"
/// at the start of its tests isn't saying it stopped for a missing tool.
pub(super) fn stopped_for_missing_tool(output: &str) -> bool {
    let text = crate::util::strip_ansi(output);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let heading = |l: &str| {
        ["==", "##", "--", "**", ">>"]
            .iter()
            .any(|h| l.starts_with(h))
    };
    lines[lines.len().saturating_sub(15)..]
        .iter()
        .any(|l| !heading(l) && crate::logbook::is_missing_line(l))
}

pub(super) fn named_missing_tool(output: &str) -> (Option<String>, Option<String>) {
    let mut tool = missing_command(output);
    let mut hint = None;
    if output.contains("could not choose a version") || output.contains("no default toolchain") {
        return (
            Some("a Rust version (rustup has none chosen yet)".into()),
            Some("rustup default stable".into()),
        );
    }
    // "shellcheck isn't installed", "shellcheck 0.11.0 is needed (found: none)"
    let phrase = crate::re!(
        r"(?i)([A-Za-z][\w.+-]*)(?: v?[\d.]+)? (?:isn't installed|is not installed|is needed)"
    );
    for l in output.lines() {
        let l = l.trim();
        let lower = l.to_ascii_lowercase();
        if tool.is_none() {
            if let Some(c) = phrase.captures(l) {
                let name = c[1].trim_matches('`');
                if !name.is_empty() && !name.eq_ignore_ascii_case("it") {
                    tool = Some(name.to_string());
                }
            }
            if let Some(i) = lower.find("no such command: ") {
                let name = l[i + 17..]
                    .trim()
                    .trim_matches(|c| c == '`' || c == '\'' || c == '"');
                if !name.is_empty() {
                    tool = Some(format!("cargo-{name}"));
                }
            }
        }
        if hint.is_none() {
            if let Some(i) = lower.find("install it with: ") {
                let h = l[i + 17..].trim().trim_end_matches('.');
                if !h.is_empty() {
                    hint = Some(h.to_string());
                }
            }
        }
    }
    (tool, hint)
}

/// The command a "command not found" line names.
pub(super) fn missing_command(output: &str) -> Option<String> {
    output.lines().find_map(|l| {
        let l = l.trim();
        let rest = l.strip_suffix(": command not found")?;
        let name = rest.rsplit(": ").next()?.trim();
        (!name.is_empty() && !name.contains(' ')).then(|| name.to_string())
    })
}

/// How to get a missing tool on CachyOS / Arch.
pub(super) fn install_hint(tool: &str) -> String {
    // Python and Node tools go into StowLock's own tools folder (one click,
    // no password, nothing system-wide); the rest come from pacman.
    if let Some(pkg) = crate::tools::python_tool(tool) {
        format!("pip install {pkg}")
    } else if let Some(pkg) = crate::tools::node_tool(tool) {
        format!("npm install -g {pkg}")
    } else {
        format!("sudo pacman -S {tool}")
    }
}

/// StowLock's shared folder for Cargo tools a workflow installs.
pub(super) fn tools_dir(dir: &Path, env: &TestEnv) -> PathBuf {
    match env.build_cache.as_ref().and_then(|c| c.parent()) {
        Some(p) => p.join("stowlock-tools"),
        None => python_env_dir(dir, env, "tools").with_extension("tools"),
    }
}

/// StowLock's own Python environment for a project's pip installs.
/// A folder name for a job ("Tests (Ubuntu)" → "tests-ubuntu").
pub(super) fn job_folder(job: &str) -> String {
    let mut out = String::new();
    for c in job.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "job".into()
    } else {
        out
    }
}

/// StowLock's own Python environment for one job's pip installs.
pub(super) fn python_env_dir(dir: &Path, env: &TestEnv, job: &str) -> PathBuf {
    match &env.build_cache {
        Some(c) => c.join("stowlock-venv").join(job_folder(job)),
        None => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            dir.hash(&mut h);
            std::env::temp_dir().join(format!(
                "stowlock-venv-{:x}-{}",
                h.finish(),
                job_folder(job)
            ))
        }
    }
}

pub(super) fn missing(tool: &str, pkg: &str) -> TestResult {
    TestResult::skipped(
        &format!("Skipped: {tool} not installed"),
        Some(&format!("sudo pacman -S {pkg}")),
    )
}
