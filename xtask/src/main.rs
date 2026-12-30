// SPDX-License-Identifier: GPL-3.0-or-later
//! StowLock's project tasks, in Rust (they were shell scripts):
//!
//!   cargo xtask check [SECTION...]     every check CI runs, in order
//!   cargo xtask sign check-secret      is MINISIGN_SECRET_KEY shaped right?
//!   cargo xtask sign sign TAG FILE...  sign with MINISIGN_SECRET_KEY
//!   cargo xtask sign verify FILE...    check FILE.minisig against the keys
//!   cargo xtask sign dry-run           all of that with a throwaway key
//!   cargo xtask pkgbuild TAG BIN OUT   the AUR files for a release
//!
//! scripts/check.sh and scripts/sign.sh run these, so CI and the release
//! workflow call them as before. No colour codes.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

/// Draw every screen, large and dark then small and light, and compare each
/// with its picture in tests/screens (or keep the new ones). Not part of
/// `check`: other fonts or tools on a machine could change a line.
fn screens(update: bool) -> u8 {
    let mode = if update { "update" } else { "check" };
    for (size, theme) in [("1180x820", "dark"), ("760x640", "light")] {
        say(&format!("Screens at {size}, {theme}"));
        let ok = std::process::Command::new("cargo")
            .args(["test", "--bin", "stowlock", "ui_tests::screens"])
            .args(["--", "--ignored", "--exact", "app::ui_tests::screens"])
            .env("STOWLOCK_SCREENS", mode)
            .env("STOWLOCK_SHOT_SIZE", size)
            .env("STOWLOCK_SHOT_THEME", theme)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return 1;
        }
    }
    0
}

fn main() -> ExitCode {
    // Always from the repo root (xtask/ is one level down).
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the repo root")
        .to_path_buf();
    if let Err(e) = std::env::set_current_dir(&root) {
        eprintln!("couldn't go to {}: {e}", root.display());
        return ExitCode::from(1);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    let code = match args.first().map(String::as_str) {
        Some("check") => check::main(&rest),
        Some("sign") => sign::main(&rest),
        Some("screens") => screens(rest.contains(&"--update")),
        Some("pkgbuild") => pkgbuild::main(&rest),
        _ => {
            say("Usage: cargo xtask check [SECTION...] | screens [--update] | sign ... | pkgbuild TAG BIN OUT");
            2
        }
    };
    ExitCode::from(code)
}

fn say(s: &str) {
    println!("{s}");
}

/// Is `tool` on PATH?
fn have(tool: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| {
            let f = d.join(tool);
            f.is_file()
                && std::fs::metadata(&f)
                    .map(|m| {
                        use std::os::unix::fs::PermissionsExt;
                        m.permissions().mode() & 0o111 != 0
                    })
                    .unwrap_or(false)
        })
    })
}

/// Run a program with its output shown; did it succeed?
fn run(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .status()
        .is_ok_and(|s| s.success())
}

/// Run a program quietly: did it succeed, and what it said (both streams).
fn capture(program: &str, args: &[&str]) -> (bool, String) {
    match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
    {
        Ok(o) => {
            let mut s = String::from_utf8_lossy(&o.stdout).into_owned();
            s.push_str(&String::from_utf8_lossy(&o.stderr));
            (o.status.success(), s)
        }
        Err(e) => (false, format!("couldn't run {program}: {e}")),
    }
}

/// A private folder of our own in the temporary folder, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(base: &Path, prefix: &str) -> std::io::Result<TempDir> {
        use std::os::unix::fs::DirBuilderExt;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        for n in 0..100u32 {
            let p = base.join(format!("{prefix}.{}.{now:x}.{n}", std::process::id()));
            match std::fs::DirBuilder::new().mode(0o700).create(&p) {
                Ok(()) => return Ok(TempDir(p)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::other("no free name"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_base() -> PathBuf {
    std::env::var_os("RUNNER_TEMP")
        .or_else(|| std::env::var_os("TMPDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

mod check {
    use super::*;

    const ALL: [&str; 7] = [
        "fmt", "clippy", "test", "build", "selftest", "shell", "sign",
    ];
    /// The shell scripts left: all POSIX sh.
    const SHELL_SCRIPTS: [&str; 3] = ["install.sh", "scripts/check.sh", "scripts/sign.sh"];

    /// Exit codes: 0 = passed, 1 = a check failed, 2 = unknown section,
    /// 3 = only tools are missing (nothing was checked).
    pub fn main(args: &[&str]) -> u8 {
        let sections: Vec<&str> = if args.is_empty() {
            ALL.to_vec()
        } else {
            args.to_vec()
        };
        if let Some(bad) = sections.iter().find(|s| !ALL.contains(s)) {
            eprintln!("Unknown section: {bad} (use: {})", ALL.join(" "));
            return 2;
        }
        if let Some(code) = need_tools(&sections) {
            return code;
        }
        for s in &sections {
            if !run_section(s) {
                say(&format!("\nFAILED: {s}"));
                return 1;
            }
        }
        say(&format!("\nAll checks passed: {}", sections.join(" ")));
        0
    }

    /// Every tool the sections need, all missing ones listed at once with
    /// the command to install them.
    fn need_tools(sections: &[&str]) -> Option<u8> {
        let mut missing: Vec<String> = Vec::new();
        let mut packages: Vec<&str> = Vec::new();
        let mut fixes: Vec<&str> = Vec::new();
        let mut add =
            |m: &mut Vec<String>, tool: &str, pkg: &'static str, fix: Option<&'static str>| {
                m.push(tool.to_string());
                if !pkg.is_empty() && !packages.contains(&pkg) {
                    packages.push(pkg);
                }
                if let Some(f) = fix {
                    fixes.push(f);
                }
            };
        for s in sections {
            match *s {
                "fmt" | "clippy" | "test" | "build" => {
                    if !capture("cargo", &["--version"]).0 {
                        add(
                            &mut missing,
                            "a Rust version",
                            "",
                            Some("rustup default stable   (rustup has no Rust chosen yet)"),
                        );
                    } else if *s == "fmt" && !capture("cargo", &["fmt", "--version"]).0 {
                        add(
                            &mut missing,
                            "rustfmt",
                            "",
                            Some("rustup component add rustfmt"),
                        );
                    } else if *s == "clippy" && !capture("cargo", &["clippy", "--version"]).0 {
                        add(
                            &mut missing,
                            "clippy",
                            "",
                            Some("rustup component add clippy"),
                        );
                    }
                }
                "shell" if !have("shellcheck") => {
                    add(&mut missing, "shellcheck", "shellcheck", None)
                }
                "sign" if !have("minisign") => add(&mut missing, "minisign", "minisign", None),
                _ => {}
            }
        }
        if missing.is_empty() {
            return None;
        }
        say("Missing tools (nothing was checked):");
        if !packages.is_empty() {
            say(&format!(
                "  Install them with: sudo pacman -S --needed {}",
                packages.join(" ")
            ));
        }
        if !fixes.is_empty() {
            say(&format!("  Then:\n  {}", fixes.join("\n  ")));
        }
        for t in &missing {
            say(&format!("  - {t}"));
        }
        Some(3)
    }

    fn section(title: &str) {
        say(&format!("\n==> {title}"));
    }

    fn run_section(s: &str) -> bool {
        match s {
            "fmt" => {
                section("Format (cargo fmt --check)");
                run("cargo", &["fmt", "--all", "--", "--check"])
            }
            "clippy" => {
                section("Lint (cargo clippy, warnings are errors)");
                run(
                    "cargo",
                    &[
                        "clippy",
                        "--workspace",
                        "--all-targets",
                        "--locked",
                        "--",
                        "-D",
                        "warnings",
                    ],
                )
            }
            "test" => {
                section("Tests (cargo test)");
                run("cargo", &["test", "--workspace", "--locked"])
            }
            "build" => {
                section("Release build (cargo build --release)");
                run(
                    "cargo",
                    &["build", "--release", "--locked", "--package", "stowlock"],
                )
            }
            "selftest" => {
                section("Self-test of the release build (--self-test --quick, then --self-test)");
                // StowLock's own checks may build into a cache folder.
                let target = std::env::var("CARGO_TARGET_DIR").unwrap_or_else(|_| "target".into());
                let bin = format!("{target}/release/stowlock");
                if !Path::new(&bin).is_file() {
                    say(&format!(
                        "No release build at {bin}: run 'sh scripts/check.sh build' first."
                    ));
                    return false;
                }
                // The quick one first: the updater runs it before swapping a
                // new version in, so every release must pass it.
                run(&bin, &["--self-test", "--quick"]) && run(&bin, &["--self-test"])
            }
            "shell" => {
                section("Shell scripts (sh -n + shellcheck -s sh)");
                SHELL_SCRIPTS.iter().all(|f| run("sh", &["-n", f]))
                    // Default severity: info-level findings fail too, as on GitHub.
                    && run("shellcheck", &[&["-s", "sh"][..], &SHELL_SCRIPTS[..]].concat())
            }
            "sign" => {
                section("Signing dry run (throwaway key: sign, verify, refuse bad secrets)");
                sign::dry_run() == 0
            }
            _ => false,
        }
    }
}

mod sign {
    use super::*;

    const APP: &str = "StowLock";

    fn repo() -> String {
        std::env::var("GITHUB_REPOSITORY").unwrap_or_else(|_| "Matt-B-007/StowLock".into())
    }

    fn primary_pub() -> PathBuf {
        std::env::var_os("PRIMARY_PUB_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| "packaging/minisign/primary.pub".into())
    }

    fn backup_pub() -> PathBuf {
        std::env::var_os("BACKUP_PUB_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| "packaging/minisign/backup.pub".into())
    }

    pub fn main(args: &[&str]) -> u8 {
        match args {
            ["check-secret"] => {
                match check_secret(std::env::var("MINISIGN_SECRET_KEY").ok().as_deref()) {
                    Ok(m) => {
                        say(&m);
                        0
                    }
                    Err(m) => {
                        say(&m);
                        1
                    }
                }
            }
            ["sign", tag, files @ ..] if !files.is_empty() => {
                let secret = std::env::var("MINISIGN_SECRET_KEY").ok();
                match sign_files(tag, files, secret.as_deref(), false) {
                    Ok(()) => 0,
                    Err(m) => {
                        say(&m);
                        1
                    }
                }
            }
            ["sign", ..] => {
                say("Usage: sh scripts/sign.sh sign TAG FILE...");
                2
            }
            ["verify", files @ ..] => match verify_files(files, &primary_pub(), &backup_pub()) {
                Ok(lines) => {
                    for l in lines {
                        say(&l);
                    }
                    0
                }
                Err(m) => {
                    say(&m);
                    1
                }
            },
            ["dry-run"] => dry_run(),
            _ => {
                say("Usage: sh scripts/sign.sh check-secret | sign TAG FILE... | verify FILE... | dry-run");
                2
            }
        }
    }

    fn fix_hint() -> String {
        format!(
            "Set it straight from the key file so nothing gets cut off:\n  gh secret set MINISIGN_SECRET_KEY -R {} < primary.key",
            repo()
        )
    }

    /// minisign 2 makes post-quantum (SLH-DSA) keys unless asked for Ed25519
    /// with -E. StowLock's keys, and every installed StowLock that checks an
    /// update, are Ed25519, so it's asked for whenever this minisign knows -E
    /// (2 or newer; 0.11 and 0.12 don't, and make Ed25519 anyway).
    fn ed25519_flag() -> Option<&'static str> {
        let (_, v) = capture("minisign", &["-v"]);
        let major: u32 = v
            .lines()
            .find_map(|l| l.strip_prefix("minisign "))
            .and_then(|r| r.split('.').next()?.trim().parse().ok())?;
        (major >= 2).then_some("-E")
    }

    /// The key line of a .pub or .key file's text (not the comment).
    fn key_line(text: &str) -> String {
        text.lines()
            .filter(|l| !l.starts_with("untrusted comment:"))
            .find(|l| !l.is_empty())
            .unwrap_or("")
            .to_string()
    }

    /// Is the secret shaped like a minisign secret key file without a
    /// password? Never prints any of it.
    pub fn check_secret(secret: Option<&str>) -> Result<String, String> {
        let secret = secret.unwrap_or("");
        if secret.is_empty() {
            return Err(format!(
                "MINISIGN_SECRET_KEY secret is missing, so this release can't be signed.\nAdd it in Settings > Secrets and variables > Actions, then re-run.\n{}",
                fix_hint()
            ));
        }
        let clean = secret.replace('\r', "");
        let lines: Vec<&str> = clean.lines().filter(|l| !l.is_empty()).collect();
        let first = lines.first().copied().unwrap_or("");
        let second = lines.get(1).copied().unwrap_or("");
        let mut problem = if first.starts_with("untrusted comment: minisign public key") {
            Some("it holds the PUBLIC key; it needs the secret key file (primary.key)".to_string())
        } else if first.starts_with("untrusted comment:") {
            match lines.len() {
                0 | 1 => Some(
                    "it has only the comment line; the key line under it is missing".to_string(),
                ),
                2 => None,
                n => Some(format!("it has {n} lines; a minisign key file has 2")),
            }
        } else if first.starts_with("RW") {
            Some(
                "it has only the key line; the 'untrusted comment:' line above it is missing"
                    .to_string(),
            )
        } else {
            Some(
                "it doesn't start with 'untrusted comment:', so it isn't a minisign key file"
                    .to_string(),
            )
        };
        if problem.is_none() {
            problem = if second.starts_with("RWRTY") {
                Some("the key has a password; the workflow needs a key made without one (minisign -G -W)".into())
            } else if second.starts_with("RWQAAEIy") {
                None
            } else if second.starts_with("RW") {
                Some("the second line isn't a minisign secret key (it may be a public key)".into())
            } else {
                Some("the second line isn't a minisign key".into())
            };
        }
        match problem {
            Some(p) => Err(format!(
                "The MINISIGN_SECRET_KEY secret is wrong: {p}.\n{}",
                fix_hint()
            )),
            None => Ok("The MINISIGN_SECRET_KEY secret looks right (2 lines, no password).".into()),
        }
    }

    /// The secret written to a private file (only this user can read it),
    /// deleted when dropped.
    struct KeyFile {
        _dir: TempDir,
        path: PathBuf,
    }

    fn write_key(secret: &str) -> Result<KeyFile, String> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let dir = TempDir::new(&temp_base(), "minisign")
            .map_err(|e| format!("couldn't make a private folder for the key: {e}"))?;
        let path = dir.0.join("key");
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| format!("couldn't write the key to a private file: {e}"))?;
        writeln!(f, "{}", secret.replace('\r', ""))
            .map_err(|e| format!("couldn't write the key: {e}"))?;
        Ok(KeyFile { _dir: dir, path })
    }

    pub fn sign_files(
        tag: &str,
        files: &[&str],
        secret: Option<&str>,
        dry_run: bool,
    ) -> Result<(), String> {
        check_secret(secret)?;
        let key = write_key(secret.unwrap_or(""))?;
        let k = key.path.display().to_string();
        let comment = format!("{APP} {tag}");
        for f in files {
            // The key file decides the kind of signature (no -E here: that's
            // for making a key). The signature's file is named outright:
            // minisign 2 would otherwise write a .minisig2 beside it.
            let sig = format!("{f}.minisig");
            let (ok, said) = capture(
                "minisign",
                &["-S", "-s", &k, "-m", f, "-x", &sig, "-t", &comment],
            );
            if !ok {
                // minisign's own words on one line, so a summary keeps them.
                let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
                if dry_run {
                    // A key minisign made a moment ago: the secret isn't involved.
                    return Err(format!("Signing {f} failed with a key minisign had just made. minisign said: {said}"));
                }
                return Err(format!(
                    "Signing {f} failed. minisign said: {said}\nIf it said the secret key couldn't be loaded, the\nMINISIGN_SECRET_KEY secret's contents are wrong; the workflow is fine.\n{}",
                    fix_hint()
                ));
            }
            say(&format!("Signed {f}"));
        }
        Ok(())
    }

    pub fn verify_files(
        files: &[&str],
        primary: &Path,
        backup: &Path,
    ) -> Result<Vec<String>, String> {
        let read = |p: &Path| {
            std::fs::read_to_string(p)
                .map(|t| key_line(&t))
                .map_err(|e| format!("couldn't read {}: {e}", p.display()))
        };
        let (pk, bk) = (read(primary)?, read(backup)?);
        let mut out = Vec::new();
        for f in files {
            let sig = format!("{f}.minisig");
            let with =
                |key: &str| capture("minisign", &["-V", "-q", "-P", key, "-m", f, "-x", &sig]).0;
            if with(&pk) {
                out.push(format!("{f}: signed with the primary key"));
            } else if with(&bk) {
                out.push(format!("{f}: signed with the backup key"));
            } else {
                return Err(format!(
                    "{f}.minisig doesn't verify with either public key, so nothing was published."
                ));
            }
        }
        Ok(out)
    }

    /// Sign and verify with a throwaway key, and make sure bad secrets and
    /// strangers' signatures are refused. Runs on every push.
    pub fn dry_run() -> u8 {
        let base = temp_base();
        let work = match TempDir::new(&base, "sign-dry-run") {
            Ok(w) => w,
            Err(_) => {
                say(&format!(
                    "Dry run: couldn't make a temporary folder in {}.",
                    base.display()
                ));
                return 1;
            }
        };
        let version = capture("minisign", &["-v"])
            .1
            .lines()
            .next()
            .unwrap_or("")
            .to_string();
        let (pubf, keyf) = (work.0.join("test.pub"), work.0.join("test.key"));
        let (p, k) = (pubf.display().to_string(), keyf.display().to_string());
        let mut gen = vec!["-G"];
        gen.extend(ed25519_flag());
        gen.extend(["-W", "-f", "-p", &p, "-s", &k]);
        let (ok, out) = capture("minisign", &gen);
        if !ok {
            say(&format!(
                "Dry run: minisign ({version}) couldn't make a throwaway key. minisign said: {}",
                out.split_whitespace().collect::<Vec<_>>().join(" ")
            ));
            return 1;
        }
        let sums = work.0.join("SHA256SUMS");
        if std::fs::write(&sums, "abc  stowlock-linux-x86_64\n").is_err() {
            say("Dry run: couldn't write a file to sign.");
            return 1;
        }
        let s = sums.display().to_string();
        let secret = std::fs::read_to_string(&keyf).unwrap_or_default();
        if let Err(e) = sign_files("v0.0.0-dry-run", &[&s], Some(&secret), true) {
            say(&format!(
                "Dry run: signing with a throwaway key failed (minisign: {version}):\n{e}"
            ));
            return 1;
        }
        if let Err(e) = verify_files(&[&s], &pubf, &backup_pub()) {
            say(&format!(
                "Dry run: a signature from the test key didn't verify (minisign: {version}):\n{e}"
            ));
            return 1;
        }
        // The real keys must refuse a stranger's signature.
        if verify_files(&[&s], &primary_pub(), &backup_pub()).is_ok() {
            say("Dry run: StowLock's public keys accepted a stranger's signature.");
            return 1;
        }
        // Common paste mistakes must be caught before signing.
        let only_key = key_line(&secret);
        let public = std::fs::read_to_string(&pubf).unwrap_or_default();
        for bad in ["", only_key.as_str(), public.as_str()] {
            if check_secret(Some(bad)).is_ok() {
                say("Dry run: a wrongly pasted secret wasn't caught.");
                return 1;
            }
        }
        say("Signing dry run passed: sign, verify with either key, refuse strangers and bad secrets.");
        0
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const SECRET: &str = "untrusted comment: minisign encrypted secret key\nRWQAAEIyoAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n";

        #[test]
        fn wrongly_pasted_secrets_are_named_without_showing_them() {
            assert!(check_secret(Some(SECRET)).is_ok());
            assert!(
                check_secret(Some(&SECRET.replace('\n', "\r\n"))).is_ok(),
                "Windows line ends are fine"
            );
            let err = |s: &str| check_secret(Some(s)).unwrap_err();
            assert!(check_secret(None).unwrap_err().contains("missing"));
            assert!(
                err("untrusted comment: minisign public key ABC\nRWQxyz\n").contains("PUBLIC key")
            );
            assert!(err("untrusted comment: minisign encrypted secret key\n")
                .contains("only the comment line"));
            assert!(err("RWQAAEIyoAAAA\n").contains("only the key line"));
            assert!(err("hello\nthere\n").contains("isn't a minisign key file"));
            assert!(err("untrusted comment: x\nRWRTYxyz\n").contains("password"));
            assert!(err("untrusted comment: x\nRWQ123\n").contains("may be a public key"));
            assert!(err("untrusted comment: x\nRWQAAEIy\nextra\n").contains("3 lines"));
            // Never the key itself.
            assert!(!err("untrusted comment: x\nRWQsecretbits\n").contains("secretbits"));
        }

        #[test]
        fn the_key_line_is_the_one_that_isnt_a_comment() {
            assert_eq!(key_line("untrusted comment: a\n\nRWQ1\n"), "RWQ1");
            assert_eq!(key_line(""), "");
        }
    }
}

mod pkgbuild {
    use super::*;
    use sha2::{Digest, Sha256};

    const REPO: &str = "Matt-B-007/StowLock";

    pub fn main(args: &[&str]) -> u8 {
        let [tag, bin, out] = args else {
            say("Usage: cargo xtask pkgbuild TAG BINARY OUT-DIR");
            return 2;
        };
        match write(tag, Path::new(bin), Path::new(out)) {
            Ok(pkg) => {
                say(&pkg);
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        }
    }

    /// Arch versions can't contain "-": 0.1.0-beta.3 → 0.1.0beta3 (sorts
    /// before 0.1.0).
    pub fn pkgver(ver: &str) -> String {
        let mut v = ver.to_string();
        for pre in ["alpha", "beta", "rc"] {
            let dash = format!("-{pre}");
            if let Some(i) = v.find(&dash) {
                let after = i + dash.len();
                let skip = usize::from(v[after..].starts_with('.'));
                v = format!("{}{pre}{}", &v[..i], &v[after + skip..]);
                break;
            }
        }
        v.replace('-', "_")
    }

    /// Betas go to stowlock-beta-bin, full releases to stowlock-bin.
    pub fn package_for(ver: &str) -> &'static str {
        if ver.contains('-') {
            "stowlock-beta-bin"
        } else {
            "stowlock-bin"
        }
    }

    fn sha256(p: &Path) -> Result<String, String> {
        let bytes = std::fs::read(p).map_err(|e| format!("couldn't read {}: {e}", p.display()))?;
        Ok(Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect())
    }

    /// Writes PKGBUILD and .SRCINFO into `out`; returns the package's name.
    fn write(tag: &str, bin: &Path, out: &Path) -> Result<String, String> {
        let ver = tag.strip_prefix('v').unwrap_or(tag);
        let pkgver = pkgver(ver);
        let pkg = package_for(ver);
        let url = format!("https://github.com/{REPO}");
        let raw = format!("https://raw.githubusercontent.com/{REPO}/{tag}");
        let (sb, ss, sl) = (
            sha256(bin)?,
            sha256(Path::new("assets/stowlock.svg"))?,
            sha256(Path::new("LICENSE"))?,
        );
        std::fs::create_dir_all(out)
            .map_err(|e| format!("couldn't make {}: {e}", out.display()))?;
        let pkgbuild = format!(
            r#"# Maintainer: Matt-B-007 <https://github.com/Matt-B-007>
# Generated by StowLock's release workflow; edit xtask/src/main.rs (pkgbuild) instead.
pkgname={pkg}
pkgver={pkgver}
pkgrel=1
pkgdesc="Turn project zips into clean, tested GitHub repos and releases"
arch=('x86_64')
url="{url}"
license=('GPL-3.0-or-later')
depends=('git' 'github-cli' 'libgcc' 'glibc' 'fontconfig' 'freetype2')
optdepends=('xdg-desktop-portal: file pickers' 'kdialog: questions when the window cannot open (KDE)' 'zenity: questions when the window cannot open (GNOME)')
provides=('stowlock')
conflicts=('stowlock' 'stowlock-bin' 'stowlock-beta-bin')
options=('!strip' '!debug')
source=("stowlock-{ver}::{url}/releases/download/{tag}/stowlock-linux-x86_64"
        "stowlock-{ver}.svg::{raw}/assets/stowlock.svg"
        "LICENSE-{ver}::{raw}/LICENSE")
sha256sums=('{sb}'
            '{ss}'
            '{sl}')

package() {{
  install -Dm755 "stowlock-{ver}" "$pkgdir/usr/bin/stowlock"
  install -Dm644 "stowlock-{ver}.svg" "$pkgdir/usr/share/icons/hicolor/scalable/apps/stowlock.svg"
  install -Dm644 "LICENSE-{ver}" "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
  install -Dm644 /dev/stdin "$pkgdir/usr/share/applications/stowlock.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=StowLock
Comment=Turn project zips into clean, tested GitHub repos
Exec=stowlock %f
Icon=stowlock
Terminal=false
Categories=Development;
MimeType=application/zip;
DESKTOP
}}
"#
        );
        let srcinfo = format!(
            "pkgbase = {pkg}
\tpkgdesc = Turn project zips into clean, tested GitHub repos and releases
\tpkgver = {pkgver}
\tpkgrel = 1
\turl = {url}
\tarch = x86_64
\tlicense = GPL-3.0-or-later
\tdepends = git
\tdepends = github-cli
\tdepends = libgcc
\tdepends = glibc
\tdepends = fontconfig
\tdepends = freetype2
\toptdepends = xdg-desktop-portal: file pickers
\toptdepends = kdialog: questions when the window cannot open (KDE)
\toptdepends = zenity: questions when the window cannot open (GNOME)
\tprovides = stowlock
\tconflicts = stowlock
\tconflicts = stowlock-bin
\tconflicts = stowlock-beta-bin
\toptions = !strip
\toptions = !debug
\tsource = stowlock-{ver}::{url}/releases/download/{tag}/stowlock-linux-x86_64
\tsource = stowlock-{ver}.svg::{raw}/assets/stowlock.svg
\tsource = LICENSE-{ver}::{raw}/LICENSE
\tsha256sums = {sb}
\tsha256sums = {ss}
\tsha256sums = {sl}

pkgname = {pkg}
"
        );
        std::fs::write(out.join("PKGBUILD"), pkgbuild)
            .map_err(|e| format!("couldn't write PKGBUILD: {e}"))?;
        std::fs::write(out.join(".SRCINFO"), srcinfo)
            .map_err(|e| format!("couldn't write .SRCINFO: {e}"))?;
        Ok(pkg.to_string())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The PKGBUILD and .SRCINFO name the same packages, and not
        /// gcc-libs: Arch split it up, and nothing installs it any more.
        #[test]
        fn the_package_asks_for_what_arch_has() {
            let me = include_str!("main.rs");
            let line = me.lines().find(|l| l.starts_with("depends=(")).unwrap();
            let build: Vec<&str> = line.split('\'').skip(1).step_by(2).collect();
            let info: Vec<&str> = me
                .lines()
                .filter_map(|l| l.strip_prefix("\\tdepends = "))
                .collect();
            assert_eq!(build, info);
            assert!(build.contains(&"libgcc"), "{build:?}");
            assert!(!build.contains(&"gcc-libs"), "{build:?}");
        }

        #[test]
        fn arch_versions_have_no_dashes() {
            assert_eq!(pkgver("0.1.0-beta.3"), "0.1.0beta3");
            assert_eq!(pkgver("0.6.0-beta.12"), "0.6.0beta12");
            assert_eq!(pkgver("1.0.0-rc1"), "1.0.0rc1");
            assert_eq!(pkgver("1.0.0"), "1.0.0");
            assert_eq!(pkgver("1.0.0-pre-1"), "1.0.0_pre_1");
            assert_eq!(package_for("0.6.0-beta.8"), "stowlock-beta-bin");
            assert_eq!(package_for("0.6.0"), "stowlock-bin");
        }
    }
}
