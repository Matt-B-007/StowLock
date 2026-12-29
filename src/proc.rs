// SPDX-License-Identifier: GPL-3.0-or-later
//! Running external commands safely: separate arguments (never a shell
//! string), timeouts, cancellation, a fuller PATH and an optional cleaned
//! environment for running untrusted project code.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Output {
    pub program: String,
    pub args: Vec<String>,
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub cancelled: bool,
    pub duration: Duration,
}

impl Output {
    pub fn ok(&self) -> bool {
        self.code == Some(0) && !self.timed_out && !self.cancelled
    }
    /// How it ended, in words: "exit 0", "exit 101", "timed out", "stopped".
    pub fn ending(&self) -> String {
        if self.timed_out {
            "timed out".into()
        } else if self.cancelled {
            "stopped".into()
        } else {
            match self.code {
                Some(c) => format!("exit {c}"),
                None => "ended by a signal".into(),
            }
        }
    }
    /// The command as a person would type it (for logs).
    pub fn command_line(&self) -> String {
        let mut s = self.program.clone();
        for a in &self.args {
            if a.contains(' ') || a.is_empty() {
                s.push_str(&format!(" \"{a}\""));
            } else {
                s.push(' ');
                s.push_str(a);
            }
        }
        s
    }
    /// stdout + stderr, trimmed.
    pub fn combined(&self) -> String {
        let mut s = self.stdout.trim_end().to_string();
        if !self.stderr.trim().is_empty() {
            if !s.is_empty() {
                s.push('\n');
            }
            s.push_str(self.stderr.trim_end());
        }
        s
    }
    pub fn stdout_trim(&self) -> String {
        self.stdout.trim().to_string()
    }
}

/// Options for one command.
#[derive(Clone, Default)]
pub struct Opts {
    pub cwd: Option<PathBuf>,
    pub timeout: Option<Duration>,
    pub cancel: Option<Arc<AtomicBool>>,
    /// Remove token-like environment variables (for running project code).
    pub scrub_env: bool,
    pub env: Vec<(String, String)>,
    pub stdin: Option<String>,
    /// Variables to leave out (for example the desktop session's).
    pub env_remove: Vec<String>,
    /// Show the output as it comes (the newest lines, for the checks card).
    pub live: bool,
}

/// The newest output lines of each running check, by project (several
/// projects can be checked at once), for showing progress while it runs.
type LiveMap<T> = std::sync::Mutex<Option<std::collections::HashMap<String, T>>>;
static LIVE: LiveMap<std::collections::VecDeque<String>> = std::sync::Mutex::new(None);
pub const LIVE_LINES: usize = 6;
static LIVE_LABEL: LiveMap<String> = std::sync::Mutex::new(None);

thread_local! {
    /// The project the work on this thread is for ("" = none).
    static LIVE_KEY: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// The check job running for each project, and since when; and how long
/// each finished job took (for the countdown and for next time).
static LIVE_JOB: LiveMap<(String, std::time::Instant)> = std::sync::Mutex::new(None);
static JOB_TIMES: LiveMap<Vec<(String, u64)>> = std::sync::Mutex::new(None);
/// When each project's current work started: the first job's time counts
/// from here, so setting up before its first step (a Python environment,
/// say) is part of it.
static WORK_START: LiveMap<std::time::Instant> = std::sync::Mutex::new(None);
/// Projects whose check ran while another project's did: they shared the
/// computer, so their times are longer than usual and aren't learned from.
static SHARED: LiveMap<bool> = std::sync::Mutex::new(None);

/// Say which project the work on this thread is for (at a job's start).
pub fn set_live_key(project: &str) {
    LIVE_KEY.with(|k| *k.borrow_mut() = project.to_string());
    // New work: the last run's job timings don't carry over.
    if let Ok(mut m) = LIVE_JOB.lock() {
        m.get_or_insert_with(Default::default).remove(project);
    }
    if let Ok(mut m) = JOB_TIMES.lock() {
        m.get_or_insert_with(Default::default).remove(project);
    }
    if let Ok(mut m) = WORK_START.lock() {
        m.get_or_insert_with(Default::default)
            .insert(project.to_string(), std::time::Instant::now());
    }
    if let Ok(mut m) = SHARED.lock() {
        m.get_or_insert_with(Default::default).remove(project);
    }
}

/// The work on this thread has ended (finished, failed or stopped): its last
/// job's time is noted, and it no longer counts as running, so it can't make
/// a later check of another project look like it shared the computer.
pub fn end_live_work() {
    let key = live_key();
    if key.is_empty() {
        return;
    }
    let last = LIVE_JOB
        .lock()
        .ok()
        .and_then(|mut m| m.get_or_insert_with(Default::default).remove(&key));
    if let Some((job, since)) = last {
        if let Ok(mut t) = JOB_TIMES.lock() {
            t.get_or_insert_with(Default::default)
                .entry(key.clone())
                .or_default()
                .push((job, since.elapsed().as_secs()));
        }
    }
    LIVE_KEY.with(|k| k.borrow_mut().clear());
}

/// Did this project's check share the computer with another's?
pub fn check_was_shared(project: &str) -> bool {
    SHARED
        .lock()
        .ok()
        .and_then(|m| m.as_ref().and_then(|m| m.get(project).copied()))
        .unwrap_or(false)
}

/// The check job running for a project and how many seconds it has run.
pub fn live_job_of(project: &str) -> Option<(String, u64)> {
    let m = LIVE_JOB.lock().ok()?;
    let (job, since) = m.as_ref()?.get(project)?;
    Some((job.clone(), since.elapsed().as_secs()))
}

/// How long each job of a project's check took, in order, the last one
/// ending now; and forget them.
pub fn take_job_times(project: &str) -> Vec<(String, u64)> {
    let last = LIVE_JOB
        .lock()
        .ok()
        .and_then(|mut m| m.get_or_insert_with(Default::default).remove(project));
    let mut times = JOB_TIMES
        .lock()
        .ok()
        .and_then(|mut m| m.get_or_insert_with(Default::default).remove(project))
        .unwrap_or_default();
    if let Some((job, since)) = last {
        times.push((job, since.elapsed().as_secs()));
    }
    times
}

/// "[test] Run the tests" -> "test".
fn job_of(label: &str) -> Option<&str> {
    label
        .strip_prefix('[')?
        .split(']')
        .next()
        .filter(|j| !j.is_empty())
}

fn live_key() -> String {
    LIVE_KEY.with(|k| k.borrow().clone())
}

/// Which step is running for a project ("[test] Tests"), for the job rows.
pub fn live_label_of(project: &str) -> String {
    LIVE_LABEL
        .lock()
        .ok()
        .and_then(|m| m.as_ref().and_then(|m| m.get(project).cloned()))
        .unwrap_or_default()
}

pub fn set_live_label(label: &str) {
    let key = live_key();
    // A new job starting: the one before it has finished.
    if let Some(job) = job_of(label) {
        if let Ok(mut m) = LIVE_JOB.lock() {
            let m = m.get_or_insert_with(Default::default);
            if m.get(&key).is_none_or(|(j, _)| j != job) {
                // The first job starts when the work did (its setup counts).
                let first = !m.contains_key(&key);
                let start = first
                    .then(|| {
                        WORK_START
                            .lock()
                            .ok()
                            .and_then(|w| w.as_ref().and_then(|w| w.get(&key).copied()))
                    })
                    .flatten()
                    .unwrap_or_else(std::time::Instant::now);
                // Another project checking at the same time: both shared.
                if m.keys().any(|k| *k != key) {
                    if let Ok(mut s) = SHARED.lock() {
                        let s = s.get_or_insert_with(Default::default);
                        for k in m.keys() {
                            s.insert(k.clone(), true);
                        }
                        s.insert(key.clone(), true);
                    }
                }
                if let Some((done, since)) = m.insert(key.clone(), (job.to_string(), start)) {
                    if let Ok(mut t) = JOB_TIMES.lock() {
                        t.get_or_insert_with(Default::default)
                            .entry(key.clone())
                            .or_default()
                            .push((done, since.elapsed().as_secs()));
                    }
                }
            }
        }
    }
    if let Ok(mut m) = LIVE_LABEL.lock() {
        m.get_or_insert_with(Default::default)
            .insert(key, label.to_string());
    }
}

/// The newest lines of a project's running check.
pub fn live_lines_of(project: &str) -> Vec<String> {
    LIVE.lock()
        .ok()
        .and_then(|m| {
            m.as_ref()
                .and_then(|m| m.get(project).map(|l| l.iter().cloned().collect()))
        })
        .unwrap_or_default()
}

fn live_clear(key: &str) {
    if let Ok(mut m) = LIVE.lock() {
        if let Some(l) = m.get_or_insert_with(Default::default).get_mut(key) {
            l.clear();
        }
    }
}

fn live_push(key: &str, text: &str) {
    let line = crate::util::strip_ansi(text);
    // A progress line rewritten with \r: keep its newest version.
    let line = line
        .rsplit('\r')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_string();
    if line.trim().is_empty() {
        return;
    }
    if let Ok(mut m) = LIVE.lock() {
        let l = m
            .get_or_insert_with(Default::default)
            .entry(key.to_string())
            .or_default();
        l.push_back(line);
        while l.len() > LIVE_LINES {
            l.pop_front();
        }
    }
}

#[cfg(test)]
mod live_job_tests {
    use super::*;

    #[test]
    fn job_times_follow_the_labels() {
        std::thread::spawn(|| {
            set_live_key("timing-test");
            assert!(live_job_of("timing-test").is_none());
            // Setting up before the first step counts toward the first job.
            std::thread::sleep(std::time::Duration::from_millis(1100));
            set_live_label("[test] Install tools");
            assert!(live_job_of("timing-test").unwrap().1 >= 1);
            set_live_label("[test] Run the tests");
            set_live_label("downloading something");
            assert_eq!(live_job_of("timing-test").unwrap().0, "test");
            set_live_label("[lint] Check");
            let t = take_job_times("timing-test");
            assert_eq!(
                t.iter().map(|(j, _)| j.as_str()).collect::<Vec<_>>(),
                ["test", "lint"]
            );
            assert!(live_job_of("timing-test").is_none());
            assert!(take_job_times("timing-test").is_empty());
        })
        .join()
        .unwrap();
    }
}

/// Read a pipe to the end; with `live`, also pass on each line as it comes.
fn read_all(mut r: impl Read, live: bool, key: &str) -> Vec<u8> {
    let mut all = Vec::new();
    if !live {
        let _ = r.read_to_end(&mut all);
        return all;
    }
    let mut buf = [0u8; 8192];
    let mut start = 0;
    loop {
        match r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                all.extend_from_slice(&buf[..n]);
                while let Some(i) = all[start..].iter().position(|b| *b == b'\n') {
                    live_push(key, &String::from_utf8_lossy(&all[start..start + i]));
                    start += i + 1;
                }
            }
        }
    }
    all
}

impl Opts {
    pub fn in_dir(dir: &Path) -> Self {
        Opts {
            cwd: Some(dir.to_path_buf()),
            timeout: Some(Duration::from_secs(120)),
            ..Default::default()
        }
    }
    pub fn default_timeout() -> Self {
        Opts {
            timeout: Some(Duration::from_secs(120)),
            ..Default::default()
        }
    }
    pub fn with_timeout(mut self, secs: u64) -> Self {
        self.timeout = Some(Duration::from_secs(secs));
        self
    }
}

/// PATH with the user's tool folders added (menu launches get a minimal PATH).
/// PATH for GitHub steps on GitHub's terms: the system's folders first, and
/// your own installed programs (~/.local/bin, ~/.cargo/bin) only at the end,
/// so an installed copy of an app never stands in for the one being checked.
/// A desktop notification, through the desktop's notification service
/// (org.freedesktop.Notifications: KDE, GNOME and the rest have one).
/// Nothing happens without one. Doesn't wait.
pub fn notify(title: &str, body: &str) {
    let (title, body) = (title.to_string(), body.to_string());
    std::thread::spawn(move || {
        let _ = notification(&title, &body, None);
    });
}

/// A notification with one button; waits (up to 10 minutes) and says
/// whether the button was pressed. Desktops without buttons just show it.
pub fn notify_and_wait(title: &str, body: &str, button: &str) -> bool {
    let (title, body, button) = (title.to_string(), body.to_string(), button.to_string());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(notification(&title, &body, Some(&button)).unwrap_or(false));
    });
    rx.recv_timeout(Duration::from_secs(600)).unwrap_or(false)
}

/// Show a notification over D-Bus; with a button, wait for it to be pressed
/// (true) or the notification to close (false).
fn notification(title: &str, body: &str, button: Option<&str>) -> zbus::Result<bool> {
    use std::collections::HashMap;
    use zbus::zvariant::Value;
    let conn = zbus::blocking::Connection::session()?;
    let proxy = zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )?;
    // Listening before it's shown, so a quick press isn't missed.
    let signals = match button {
        Some(_) => Some(proxy.receive_all_signals()?),
        None => None,
    };
    let actions: Vec<&str> = button.map(|b| vec!["open", b]).unwrap_or_default();
    let mut hints: HashMap<&str, Value> = HashMap::new();
    hints.insert("desktop-entry", Value::from("stowlock"));
    let id: u32 = proxy.call(
        "Notify",
        &(
            "StowLock", 0u32, "stowlock", title, body, actions, hints, -1i32,
        ),
    )?;
    let Some(signals) = signals else {
        return Ok(false);
    };
    for msg in signals {
        let header = msg.header();
        match header.member().map(|m| m.as_str()) {
            Some("ActionInvoked") => {
                if let Ok((n, action)) = msg.body().deserialize::<(u32, String)>() {
                    if n == id {
                        return Ok(action == "open");
                    }
                }
            }
            Some("NotificationClosed") => {
                if let Ok((n, _why)) = msg.body().deserialize::<(u32, u32)>() {
                    if n == id {
                        return Ok(false);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(false)
}

/// Show a count and a progress bar on StowLock's taskbar icon (KDE and
/// other desktops that follow the Unity launcher protocol). `progress` None
/// hides the bar; a count of 0 hides the number.
pub fn taskbar_progress(count: usize, progress: Option<f32>) {
    if which("gdbus").is_none() {
        return;
    }
    let props = format!(
        "{{'count': <int64 {count}>, 'count-visible': <{}>, 'progress': <{:.3}>, 'progress-visible': <{}>}}",
        count > 0,
        progress.unwrap_or(0.0).clamp(0.0, 1.0),
        progress.is_some()
    );
    let _ = run(
        "gdbus",
        &[
            "emit",
            "--session",
            "--object-path",
            "/com/stowlock/LauncherEntry",
            "--signal",
            "com.canonical.Unity.LauncherEntry.Update",
            "'application://stowlock.desktop'",
            &props,
        ],
        &Opts::default_timeout().with_timeout(5),
    );
}

pub fn checks_path() -> String {
    let home = crate::util::home_dir();
    let mine = [
        home.join(".local/bin").display().to_string(),
        home.join(".cargo/bin").display().to_string(),
    ];
    let mut parts: Vec<String> = full_path()
        .split(':')
        .filter(|s| !mine.iter().any(|m| m == s))
        .map(String::from)
        .collect();
    parts.extend(mine);
    parts.join(":")
}

pub fn full_path() -> String {
    let home = crate::util::home_dir();
    let mut parts: Vec<String> = vec![
        home.join(".cargo/bin").display().to_string(),
        home.join(".local/bin").display().to_string(),
    ];
    if let Ok(p) = std::env::var("PATH") {
        for seg in p.split(':') {
            if !seg.is_empty() && !parts.iter().any(|x| x == seg) {
                parts.push(seg.to_string());
            }
        }
    }
    for extra in ["/usr/local/bin", "/usr/bin", "/bin"] {
        if !parts.iter().any(|x| x == extra) {
            parts.push(extra.to_string());
        }
    }
    parts.join(":")
}

/// Is this environment variable name something that looks like a credential?
pub fn is_sensitive_env(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    const WORDS: [&str; 6] = [
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "API_KEY",
        "PRIVATE_KEY",
        "CREDENTIAL",
    ];
    WORDS.iter().any(|w| up.contains(w))
        || up.starts_with("GH_")
        || up.starts_with("GITHUB_")
        || up.starts_with("AWS_")
}

/// Find a program on the full PATH.
pub fn which(program: &str) -> Option<PathBuf> {
    for dir in full_path().split(':') {
        let p = Path::new(dir).join(program);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Is `program` installed? Like `which`, but the answer is kept for a few
/// seconds, for screens that ask on every frame.
pub fn have(program: &str) -> bool {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static SEEN: Mutex<Option<HashMap<String, (Instant, bool)>>> = Mutex::new(None);
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    if let Some((at, ok)) = map.get(program) {
        if at.elapsed() < Duration::from_secs(5) {
            return *ok;
        }
    }
    let ok = which(program).is_some();
    map.insert(program.to_string(), (Instant::now(), ok));
    ok
}

/// Build a Command with our PATH and environment rules applied.
pub fn command(program: &str, args: &[&str], opts: &Opts) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if opts.scrub_env {
        for (k, _) in std::env::vars_os() {
            if let Some(k) = k.to_str() {
                if is_sensitive_env(k) {
                    cmd.env_remove(k);
                }
            }
        }
    }
    cmd.env("PATH", full_path());
    // Never let git or gh stop and wait for typed input.
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    cmd.env("GH_PROMPT_DISABLED", "1");
    cmd.env("GH_NO_UPDATE_NOTIFIER", "1");
    for k in &opts.env_remove {
        cmd.env_remove(k);
    }
    for (k, v) in &opts.env {
        cmd.env(k, v);
    }
    if let Some(d) = &opts.cwd {
        cmd.current_dir(d);
    }
    cmd
}

/// Stop a command and everything it started: ask nicely, then insist.
fn stop_group(child: &mut std::process::Child) {
    let group = format!("-{}", child.id());
    let signal = |sig: &str| {
        let _ = Command::new("kill")
            .args([sig, "--", &group])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    };
    signal("-TERM");
    for _ in 0..20 {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // Whatever is left (a test program that ignores TERM) is stopped for sure.
    signal("-KILL");
    let _ = child.kill();
    let _ = child.wait();
}

/// Run a command to completion (or timeout / cancel) and capture its output.
pub fn run(program: &str, args: &[&str], opts: &Opts) -> Output {
    let start = Instant::now();
    let mut out = Output {
        program: program.to_string(),
        args: args.iter().map(|s| s.to_string()).collect(),
        code: None,
        stdout: String::new(),
        stderr: String::new(),
        timed_out: false,
        cancelled: false,
        duration: Duration::ZERO,
    };
    let mut cmd = command(program, args, opts);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    // Its own process group, so Cancel and the time limit stop everything it
    // started (a check script's cargo, rustc and test programs), not only
    // the script itself.
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.stdin(if opts.stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            out.stderr = if e.kind() == std::io::ErrorKind::NotFound {
                format!("{program}: command not found")
            } else {
                format!("{program}: {e}")
            };
            out.duration = start.elapsed();
            return out;
        }
    };
    if let Some(input) = &opts.stdin {
        if let Some(mut si) = child.stdin.take() {
            use std::io::Write;
            let _ = si.write_all(input.as_bytes());
        }
    }
    let so = child.stdout.take().expect("piped");
    let se = child.stderr.take().expect("piped");
    let live = opts.live;
    if live {
        live_clear(&live_key());
    }
    let (k1, k2) = (live_key(), live_key());
    let t_out = std::thread::spawn(move || read_all(so, live, &k1));
    let t_err = std::thread::spawn(move || read_all(se, live, &k2));
    // Check often at first (most commands finish in a few milliseconds),
    // then settle at every 25 ms for long ones.
    let mut pause = Duration::from_millis(1);
    let mut ended = None;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                out.code = status.code();
                ended = Some(start.elapsed());
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if let Some(t) = opts.timeout {
            if start.elapsed() > t {
                stop_group(&mut child);
                out.timed_out = true;
                break;
            }
        }
        if let Some(c) = &opts.cancel {
            if c.load(Ordering::Relaxed) {
                stop_group(&mut child);
                out.cancelled = true;
                break;
            }
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(25));
    }
    out.stdout = String::from_utf8_lossy(&t_out.join().unwrap_or_default()).to_string();
    out.stderr = String::from_utf8_lossy(&t_err.join().unwrap_or_default()).to_string();
    if out.timed_out {
        let secs = opts.timeout.map(|t| t.as_secs()).unwrap_or(0);
        out.stderr.push_str(&format!(
            "\n[stowlock] stopped after {secs} seconds (timeout)"
        ));
    }
    out.duration = ended.unwrap_or_else(|| start.elapsed());
    out
}

/// Start a program detached from us (terminal for Run, xdg-open, restart).
/// Ask a yes/no question with the desktop's dialog (KDE, then zenity), or in
/// the terminal if there's no dialog. No way to ask means "no".
pub fn ask_yes_no(title: &str, question: &str) -> bool {
    if which("kdialog").is_some() {
        if let Ok(s) = std::process::Command::new("kdialog")
            .args(["--title", title, "--yesno", question])
            .status()
        {
            return s.success();
        }
    }
    if which("zenity").is_some() {
        if let Ok(s) = std::process::Command::new("zenity")
            .args(["--question", "--title", title, "--text", question])
            .status()
        {
            return s.success();
        }
    }
    use std::io::{BufRead, IsTerminal, Write};
    if std::io::stdin().is_terminal() {
        print!("{question} [y/N] ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let _ = std::io::stdin().lock().read_line(&mut line);
        return matches!(line.trim(), "y" | "Y" | "yes" | "Yes");
    }
    false
}

pub fn spawn_detached(
    program: &str,
    args: &[&str],
    opts: &Opts,
) -> std::io::Result<std::process::Child> {
    let mut cmd = command(program, args, opts);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn()
}

/// Open a URL or folder with the desktop's default app.
/// Open a link, file or folder in its usual app. If that can't even start
/// (no xdg-open), a notification says so: a click that does nothing at all
/// would leave you guessing. (Callers may ignore the result for that reason.)
pub fn xdg_open(target: &str) -> Result<(), String> {
    let r = spawn_detached("xdg-open", &[target], &Opts::default())
        .map(|_| ())
        .map_err(|e| format!("couldn't open {target}: {e}"));
    if let Err(e) = &r {
        notify(
            "StowLock couldn't open that",
            &format!("{e}. Opening links and folders needs xdg-open (sudo pacman -S xdg-utils)."),
        );
    }
    r
}

/// Notifications against a stand-in notification service on a private
/// D-Bus (no desktop needed): it records what it was asked to show and
/// presses the button, as a person would.
#[cfg(test)]
mod notification_tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// What was shown: each notification's title and buttons.
    type Shown = Arc<Mutex<Vec<(String, Vec<String>)>>>;

    struct Service {
        shown: Shown,
        press: bool,
    }

    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl Service {
        #[allow(clippy::too_many_arguments)]
        async fn notify(
            &self,
            #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
            _app: String,
            _replaces: u32,
            _icon: String,
            summary: String,
            _body: String,
            actions: Vec<String>,
            _hints: std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
            _timeout: i32,
        ) -> u32 {
            self.shown.lock().unwrap().push((summary, actions.clone()));
            if !actions.is_empty() {
                if self.press {
                    let _ = Self::action_invoked(&emitter, 7, "open".into()).await;
                } else {
                    let _ = Self::notification_closed(&emitter, 7, 2).await;
                }
            }
            7
        }

        #[zbus(signal)]
        async fn action_invoked(
            e: &zbus::object_server::SignalEmitter<'_>,
            id: u32,
            action: String,
        ) -> zbus::Result<()>;

        #[zbus(signal)]
        async fn notification_closed(
            e: &zbus::object_server::SignalEmitter<'_>,
            id: u32,
            reason: u32,
        ) -> zbus::Result<()>;
    }

    #[test]
    fn a_notification_is_shown_and_its_button_heard() {
        if which("dbus-daemon").is_none() {
            eprintln!("skipped: no dbus-daemon here");
            return;
        }
        let mut daemon = std::process::Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut addr = String::new();
        {
            use std::io::BufRead;
            let out = daemon.stdout.take().unwrap();
            std::io::BufReader::new(out).read_line(&mut addr).unwrap();
        }
        let addr = addr.trim().to_string();
        // Only this test talks to a session bus in this process.
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &addr);
        for press in [true, false] {
            let shown = Arc::new(Mutex::new(Vec::new()));
            let _server = zbus::blocking::connection::Builder::address(addr.as_str())
                .unwrap()
                .name("org.freedesktop.Notifications")
                .unwrap()
                .serve_at(
                    "/org/freedesktop/Notifications",
                    Service {
                        shown: shown.clone(),
                        press,
                    },
                )
                .unwrap()
                .build()
                .unwrap();
            let pressed = notify_and_wait("Ready to push", "demo-app v0.2.0", "Push");
            assert_eq!(pressed, press, "the button press (or not) was heard");
            assert_eq!(
                shown.lock().unwrap()[0],
                (
                    "Ready to push".to_string(),
                    vec!["open".to_string(), "Push".to_string()]
                )
            );
            notification("Plain", "no button", None).unwrap();
            assert_eq!(shown.lock().unwrap().len(), 2);
        }
        let _ = daemon.kill();
        let _ = daemon.wait();
    }
}

#[cfg(test)]
mod shared_tests {
    use super::*;

    #[test]
    fn checks_side_by_side_are_marked_shared() {
        let start = |p: &'static str| {
            std::thread::spawn(move || {
                set_live_key(p);
                set_live_label("[test] Run the tests");
            })
            .join()
            .unwrap()
        };
        start("shared-a");
        start("shared-b");
        assert!(check_was_shared("shared-a") && check_was_shared("shared-b"));
        let _ = take_job_times("shared-a");
        let _ = take_job_times("shared-b");
        // Alone: not shared (a new check forgets the last one's mark).
        start("alone-c");
        let others_running = LIVE_JOB
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|m| m.keys().any(|k| k != "alone-c"));
        if !others_running {
            assert!(!check_was_shared("alone-c"));
        }
        let _ = take_job_times("alone-c");
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn live_output_keeps_the_whole_output_too() {
        let text = "one\ntwo\r50%\rthree\nfour (no newline)";
        let plain = read_all(text.as_bytes(), false, "");
        let live = read_all(text.as_bytes(), true, "");
        assert_eq!(plain, live);
        assert_eq!(String::from_utf8(live).unwrap(), text);
    }

    #[test]
    fn cancel_stops_everything_the_command_started() {
        // Like a check script running cargo: the script waits on programs it
        // started. Cancel must stop them too, not wait for them to finish.
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            c2.store(true, Ordering::Relaxed);
        });
        let mut opts = Opts::default_timeout();
        opts.cancel = Some(cancel);
        let t = Instant::now();
        let o = run("sh", &["-c", "sleep 30 & sleep 30; wait"], &opts);
        assert!(o.cancelled);
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "took {:?}",
            t.elapsed()
        );
    }

    #[test]
    fn the_time_limit_stops_everything_too() {
        let t = Instant::now();
        let o = run(
            "sh",
            &["-c", "sh -c 'trap \"\" TERM; sleep 30' & sleep 30; wait"],
            &Opts::default_timeout().with_timeout(1),
        );
        assert!(o.timed_out);
        assert!(
            t.elapsed() < Duration::from_secs(6),
            "took {:?}",
            t.elapsed()
        );
    }

    use super::*;

    #[test]
    fn runs_and_captures() {
        let o = run(
            "sh",
            &["-c", "echo hi; echo err 1>&2; exit 3"],
            &Opts::default_timeout(),
        );
        assert_eq!(o.code, Some(3));
        assert_eq!(o.stdout.trim(), "hi");
        assert!(o.stderr.contains("err"));
    }

    #[test]
    fn times_out() {
        let o = run(
            "sleep",
            &["5"],
            &Opts {
                timeout: Some(Duration::from_millis(200)),
                ..Default::default()
            },
        );
        assert!(o.timed_out);
        assert!(!o.ok());
    }

    #[test]
    fn missing_program_is_reported() {
        let o = run("definitely-not-a-program-xyz", &[], &Opts::default());
        assert!(o.stderr.contains("command not found"));
    }

    #[test]
    fn scrubs_sensitive_env() {
        assert!(is_sensitive_env("GITHUB_TOKEN"));
        assert!(is_sensitive_env("my_api_key"));
        assert!(is_sensitive_env("AWS_REGION"));
        assert!(!is_sensitive_env("HOME"));
        let opts = Opts {
            scrub_env: true,
            env: vec![],
            timeout: Some(Duration::from_secs(5)),
            ..Default::default()
        };
        // SAFETY: tests in this module don't read this variable concurrently.
        std::env::set_var("STOWLOCK_TEST_SECRET", "abc");
        let o = run("sh", &["-c", "echo ${STOWLOCK_TEST_SECRET:-none}"], &opts);
        assert_eq!(o.stdout.trim(), "none");
    }

    #[test]
    fn quick_commands_are_timed_honestly() {
        let o = run("true", &[], &Opts::default_timeout());
        assert!(o.ok());
        assert!(o.duration < Duration::from_millis(20), "{:?}", o.duration);
    }

    #[test]
    fn have_agrees_with_which() {
        assert_eq!(have("sh"), which("sh").is_some());
        assert!(!have("surely-not-a-real-program-xyz"));
        // Asked again: the kept answer.
        assert!(!have("surely-not-a-real-program-xyz"));
    }
}
