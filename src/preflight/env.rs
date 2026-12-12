// SPDX-License-Identifier: GPL-3.0-or-later
//! The environment a check runs in: its own home, the sandbox, GitHub's
//! language and time zone, and the variables that are kept out.

use super::*;

pub(super) fn run_step(dir: &Path, program: &str, args: &[&str], env: &TestEnv) -> Output {
    run_step_with(dir, program, args, env, &[])
}

pub(super) fn run_step_with(
    dir: &Path,
    program: &str,
    args: &[&str],
    env: &TestEnv,
    extra: &[(String, String)],
) -> Output {
    run_step_labelled(dir, program, args, env, extra, &[], None, env.timeout_secs)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_step_labelled(
    dir: &Path,
    program: &str,
    args: &[&str],
    env: &TestEnv,
    extra: &[(String, String)],
    remove: &[String],
    label: Option<&str>,
    timeout_secs: u64,
) -> Output {
    if let Some(l) = label {
        crate::proc::set_live_label(l);
    }
    // In the sandbox, the program runs inside bubblewrap.
    let asked = (
        program.to_string(),
        args.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
    );
    let wrapped = sandbox_for(env, extra).map(|mut sb| {
        // The build cache appears as ./target (see TargetLink).
        if let Some(c) = &env.build_cache {
            let t = dir.join("target");
            let empty = std::fs::read_dir(&t).is_ok_and(|mut d| d.next().is_none());
            if t.is_dir() && !t.is_symlink() && empty {
                sb.binds.push((c.clone(), t));
            }
        }
        sb.wrap(dir, program, args)
    });
    let (program, args): (&str, Vec<&str>) = match &wrapped {
        Some(w) => ("bwrap", w.iter().map(String::as_str).collect()),
        None => (program, args.to_vec()),
    };
    let args = &args[..];
    let opts = Opts {
        cwd: Some(dir.to_path_buf()),
        timeout: Some(Duration::from_secs(timeout_secs)),
        cancel: Some(env.cancel.clone()),
        scrub_env: !env.pass_env,
        env: {
            let mut e = vec![("CI".into(), "true".into())];
            if let Some(c) = &env.build_cache {
                e.push(("CARGO_TARGET_DIR".into(), c.display().to_string()));
            }
            e.extend(extra.iter().cloned());
            e
        },
        stdin: None,
        env_remove: remove.to_vec(),
        live: true,
    };
    let mut o = proc::run(program, args, &opts);
    // Show the command that was asked for, not the sandbox around it.
    if wrapped.is_some() {
        o.program = asked.0;
        o.args = asked.1;
    }
    match label {
        Some(l) => env.log.command_as("tests", l, &o),
        None => env.log.command("tests", &o),
    }
    o
}

/// What in ~/.cargo a check may never change: its programs and settings.
pub(super) const CARGO_LOCKED: [&str; 6] =
    ["bin", "env", "env.fish", "env.nu", "config", "config.toml"];

/// cargo's settings files that didn't exist before the checks are removed
/// after them: a check mustn't leave settings behind (a `rustc-wrapper`
/// would run with every later build).
pub(super) struct CargoSettingsGuard(Vec<PathBuf>);

impl CargoSettingsGuard {
    pub(super) fn new(env: &TestEnv) -> Option<Self> {
        if !sandboxed(env) {
            return None;
        }
        let cargo_home = std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| crate::util::home_dir().join(".cargo"));
        let missing = ["config", "config.toml"]
            .iter()
            .map(|f| cargo_home.join(f))
            .filter(|p| !p.exists())
            .collect();
        Some(Self(missing))
    }
}

impl Drop for CargoSettingsGuard {
    fn drop(&mut self) {
        for p in &self.0 {
            if p.is_file() {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// Will steps run in the sandbox?
pub(super) fn sandboxed(env: &TestEnv) -> bool {
    env.sandbox && env.clean_home && env.build_cache.is_some() && crate::sandbox::available()
}

/// Variables that point tools at certificates: the only files in your home
/// folder the sandbox shows because the environment names them.
pub(super) const CERT_VARS: [&str; 9] = [
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "CURL_CA_BUNDLE",
    "REQUESTS_CA_BUNDLE",
    "NODE_EXTRA_CA_CERTS",
    "GIT_SSL_CAINFO",
    "CARGO_HTTP_CAINFO",
    "PIP_CERT",
    "AWS_CA_BUNDLE",
];

/// The sandbox for a step, when sandboxed checks are on and possible: the
/// project and caches writable, the tools on the PATH readable, the rest of
/// the home folder hidden.
pub(super) fn sandbox_for(
    env: &TestEnv,
    extra: &[(String, String)],
) -> Option<crate::sandbox::Sandbox> {
    if !sandboxed(env) {
        return None;
    }
    let cache = env.build_cache.as_ref()?;
    let home = crate::util::home_dir();
    let var = |name: &str, default: PathBuf| {
        extra
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| PathBuf::from(v))
            .or_else(|| std::env::var_os(name).map(PathBuf::from))
            .unwrap_or(default)
    };
    let cargo_home = var("CARGO_HOME", home.join(".cargo"));
    let rustup_home = var("RUSTUP_HOME", home.join(".rustup"));
    let gopath = var("GOPATH", home.join("go"));
    let tmp = cache.join("stowlock-tmp");
    std::fs::create_dir_all(&tmp).ok()?;
    // ~/.cargo can be written (download caches, cargo audit's and cargo
    // deny's advisory databases and their lock files), but the programs in
    // ~/.cargo/bin and cargo's settings stay read-only, so a check can't swap
    // a program you run later. Rustup's toolchains are read-only too.
    let mut writable = vec![
        cache.clone(),
        cache
            .parent()
            .map(|p| p.join("stowlock-tools"))
            .unwrap_or_else(|| cache.join("stowlock-tools")),
        cargo_home.clone(),
        var("PIP_CACHE_DIR", home.join(".cache/pip")),
        var("npm_config_cache", home.join(".npm/_cacache")),
        gopath.join("pkg"),
        var("GOCACHE", home.join(".cache/go-build")),
    ];
    if let Some((_, h)) = extra.iter().find(|(k, _)| k == "HOME") {
        writable.push(PathBuf::from(h));
    }
    // A language's own tools folder in the home folder (Flutter keeps its
    // caches inside its SDK): writable, as the tool needs.
    for (k, v) in extra {
        if k == SANDBOX_WRITE {
            writable.extend(
                v.split(':')
                    .map(PathBuf::from)
                    .filter(|p| tool_folder_ok(p, &home)),
            );
        }
    }
    // Readable: Rust itself, tools on the PATH that live in the home folder
    // (~/.local/bin), and certificate files the environment points to.
    let mut readable: Vec<PathBuf> = vec![cargo_home.clone(), rustup_home];
    readable.extend(
        extra
            .iter()
            .filter(|(k, _)| k == "PATH")
            .flat_map(|(_, v)| v.split(':').map(PathBuf::from).collect::<Vec<_>>())
            .chain([home.join(".local/bin"), home.join(".local/lib")])
            .filter(|p| p.starts_with(&home)),
    );
    // Tools installed in the home folder (~/.bun, ~/.dotnet, an npm
    // folder): readable, so a check can run them.
    for (k, v) in extra {
        if k == SANDBOX_READ {
            readable.extend(
                v.split(':')
                    .map(PathBuf::from)
                    .filter(|p| tool_folder_ok(p, &home)),
            );
        }
    }
    for name in CERT_VARS {
        let value = extra
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
            .or_else(|| std::env::var(name).ok());
        if let Some(v) = value {
            let p = PathBuf::from(v);
            if p.is_absolute() && p.starts_with(&home) && p != home && p.exists() {
                readable.push(p);
            }
        }
    }
    readable.sort();
    readable.dedup();
    Some(crate::sandbox::Sandbox {
        home,
        writable,
        readable,
        locked: CARGO_LOCKED.iter().map(|f| cargo_home.join(f)).collect(),
        // A crates.io login stays private even though ~/.cargo is shared.
        hidden_files: vec![
            cargo_home.join("credentials.toml"),
            cargo_home.join("credentials"),
        ],
        binds: Vec::new(),
        tmp,
        offline: env.offline,
    })
}

/// The desktop session's variables: GitHub's machine has none, and apps read
/// them to decide how to look (effects, scaling, theme).
/// Language settings that would override LANG=C.UTF-8 (GitHub sets none).
pub(super) const LOCALE_VARS: &[&str] = &[
    "LC_ALL",
    "LC_COLLATE",
    "LC_CTYPE",
    "LC_MESSAGES",
    "LC_NUMERIC",
    "LC_TIME",
    "LC_MONETARY",
    "LC_PAPER",
    "LC_NAME",
    "LC_ADDRESS",
    "LC_TELEPHONE",
    "LC_MEASUREMENT",
    "LC_IDENTIFICATION",
    "LANGUAGE",
];

pub(super) const SESSION_VARS: &[&str] = &[
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_TYPE",
    "XDG_SESSION_DESKTOP",
    "XDG_SESSION_ID",
    "XDG_SESSION_CLASS",
    "XDG_SEAT",
    "XDG_VTNR",
    "DESKTOP_SESSION",
    "SESSION_MANAGER",
    "DBUS_SESSION_BUS_ADDRESS",
    "KDE_FULL_SESSION",
    "KDE_SESSION_VERSION",
    "KDE_SESSION_UID",
    "KDE_APPLICATIONS_AS_SCOPE",
    "GNOME_DESKTOP_SESSION_ID",
    "GNOME_SETUP_DISPLAY",
    "QT_QPA_PLATFORMTHEME",
    "QT_STYLE_OVERRIDE",
    "QT_AUTO_SCREEN_SCALE_FACTOR",
    "QT_SCREEN_SCALE_FACTORS",
    "QT_SCALE_FACTOR",
    "PLASMA_USE_QT_SCALING",
    "GTK_THEME",
    "GTK_MODULES",
    "GDK_SCALE",
    "GDK_BACKEND",
    "XCURSOR_THEME",
    "XCURSOR_SIZE",
    "SSH_AUTH_SOCK",
    "GPG_AGENT_INFO",
];

/// A fresh home folder for GitHub steps: (variables to set, variables to drop).
/// Tool caches (Rust, pip, npm, Go) still point at the real ones, so it stays fast.
/// Variables to set, and variables to leave out.
pub(super) type EnvChanges = (Vec<(String, String)>, Vec<String>);

/// A short name for something long (8 hex digits).
pub(super) fn short_id(s: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

/// A job's runtime folder with a short path: (where it is, the path the
/// job sees). In the sandbox, /tmp is the project's own sandbox folder, so
/// the job sees "/tmp/stowlock-run/<id>". Without it, it's
/// "/tmp/stowlock-run-<you>/<id>", in a folder only you can open.
pub(super) fn runtime_dir(env: &TestEnv, job: &str) -> Option<(PathBuf, PathBuf)> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let cache = env.build_cache.as_ref();
    let id = short_id(&format!(
        "{}/{job}",
        cache.map(|c| c.display().to_string()).unwrap_or_default()
    ));
    if sandboxed(env) {
        let real = cache?.join("stowlock-tmp").join("stowlock-run").join(&id);
        return Some((real, PathBuf::from("/tmp/stowlock-run").join(id)));
    }
    let me = std::fs::metadata(crate::util::home_dir()).ok()?.uid();
    let base = std::env::temp_dir().join(format!("stowlock-run-{me}"));
    let _ = std::fs::create_dir(&base);
    // Only a folder that's ours and closed to everyone else.
    let m = std::fs::symlink_metadata(&base).ok()?;
    if !m.is_dir() || m.uid() != me {
        return None;
    }
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700)).ok()?;
    let real = base.join(id);
    Some((real.clone(), real))
}

pub(super) fn clean_home(dir: &Path, env: &TestEnv, job: &str) -> Option<EnvChanges> {
    let real = std::env::var("HOME").ok().filter(|h| !h.is_empty())?;
    // Each job its own fresh home, like GitHub's separate machines.
    let home = match &env.build_cache {
        Some(c) => c.join("stowlock-home").join(job_folder(job)),
        None => python_env_dir(dir, env, job).with_extension("home"),
    };
    let _ = std::fs::remove_dir_all(&home);
    for d in [".config", ".local/share", ".local/state", ".cache"] {
        std::fs::create_dir_all(home.join(d)).ok()?;
    }
    // The runtime folder (where PipeWire, D-Bus and the like put their
    // sockets) has a short path, like GitHub's /run/user/1001: a socket's
    // path can't be longer than 108 bytes, and one under the build cache
    // could be ("pa_context_connect() failed: Connection refused").
    let (runtime, runtime_seen) = runtime_dir(env, job).unwrap_or_else(|| {
        let r = home.join(".run");
        (r.clone(), r)
    });
    let _ = std::fs::remove_dir_all(&runtime);
    std::fs::create_dir_all(&runtime).ok()?;
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700));
    }
    let runtime = runtime_seen;
    let h = |p: &str| home.join(p).display().to_string();
    let keep = |var: &str, default: String| std::env::var(var).unwrap_or(default);
    let set = vec![
        ("HOME".into(), home.display().to_string()),
        ("XDG_CONFIG_HOME".into(), h(".config")),
        ("XDG_DATA_HOME".into(), h(".local/share")),
        ("XDG_STATE_HOME".into(), h(".local/state")),
        ("XDG_CACHE_HOME".into(), h(".cache")),
        ("XDG_RUNTIME_DIR".into(), runtime.display().to_string()),
        (
            "CARGO_HOME".into(),
            keep("CARGO_HOME", format!("{real}/.cargo")),
        ),
        (
            "RUSTUP_HOME".into(),
            keep("RUSTUP_HOME", format!("{real}/.rustup")),
        ),
        (
            "PIP_CACHE_DIR".into(),
            keep("PIP_CACHE_DIR", format!("{real}/.cache/pip")),
        ),
        (
            "npm_config_cache".into(),
            keep("npm_config_cache", format!("{real}/.npm")),
        ),
        // GitHub's machines: plain C.UTF-8 and UTC. Your own language
        // settings sort and format differently ("engine.py" before
        // "__init__.py"; dates in your time zone), so tests that pass on
        // GitHub could fail here, or the other way round.
        ("LANG".into(), "C.UTF-8".into()),
        ("TZ".into(), "UTC".into()),
        ("GOPATH".into(), keep("GOPATH", format!("{real}/go"))),
        (
            "GOCACHE".into(),
            keep("GOCACHE", format!("{real}/.cache/go-build")),
        ),
    ];
    let unset = SESSION_VARS
        .iter()
        .chain(LOCALE_VARS)
        .map(|v| v.to_string())
        .collect();
    Some((set, unset))
}

/// The failures mention this computer itself (a running program, your real
/// home folder), not the project: they'd likely pass on GitHub.
/// Where cargo and rustup keep downloaded libraries and toolchains.
pub(super) fn tool_homes() -> Vec<PathBuf> {
    let home = std::env::var("HOME").ok().filter(|h| h.len() > 1);
    let mut out = Vec::new();
    for (var, default) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
        if let Some(v) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            out.push(PathBuf::from(v));
        }
        if let Some(h) = &home {
            out.push(Path::new(h).join(default));
        }
    }
    out
}

/// Extra folders a sandboxed step may read, or change (colon-separated),
/// passed with its environment.
pub(super) const SANDBOX_READ: &str = "STOWLOCK_SANDBOX_READ";
pub(super) const SANDBOX_WRITE: &str = "STOWLOCK_SANDBOX_WRITE";

/// A tool folder the sandbox may show: inside a home folder, and never a
/// home folder itself.
pub(super) fn tool_folder_ok(p: &Path, home: &Path) -> bool {
    let in_home = p.starts_with(home) && p != home;
    let in_other = p
        .strip_prefix("/home")
        .map(|r| r.components().count() >= 2)
        .unwrap_or(false);
    in_home || in_other
}

/// The folder in the home folder that holds an installed program, for the
/// sandbox to show: ~/.bun for ~/.bun/bin/bun, ~/.npm-global for an npm
/// install (following the link to where it really is), ~/.local/share/x for
/// ~/.local/share/x/bin/y. None for programs outside the home folder, and
/// never the home folder itself or a private folder in it.
pub(super) fn tool_root(program: &str, home: &Path) -> Option<PathBuf> {
    let path = proc::which(program)?;
    let real = std::fs::canonicalize(&path).unwrap_or(path);
    // The home folder it's in: yours, or (when StowLock runs as another
    // user, like root with sudo) the one under /home it was installed in.
    let base = if real.starts_with(home) {
        home.to_path_buf()
    } else {
        let mut c = real.strip_prefix("/home").ok()?.components();
        Path::new("/home").join(c.next()?)
    };
    let home = base.as_path();
    let rel = real.strip_prefix(home).ok()?;
    let mut parts = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string());
    let first = parts.next()?;
    if matches!(
        first.as_str(),
        ".ssh" | ".gnupg" | ".config" | ".password-store" | ".mozilla" | ".pki"
    ) {
        return None;
    }
    // ~/.local/bin is shown already; ~/.local/share/<tool> is its own root.
    if first == ".local" {
        let second = parts.next()?;
        if second == "share" || second == "lib" {
            let third = parts.next()?;
            return Some(home.join(".local").join(second).join(third));
        }
        return None;
    }
    // A loose program right in the home folder: just that file's folder.
    parts.next()?;
    Some(home.join(first))
}
