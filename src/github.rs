// SPDX-License-Identifier: GPL-3.0-or-later
//! All GitHub access goes through the `GitHubApi` trait: the real one drives
//! the `gh` command; the fake one uses local bare git repos so tests and the
//! self-test never touch GitHub.

use crate::git;
use crate::logbook::Logger;
use crate::proc::{self, Opts};
use crate::util::{Ctx, Res};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct RepoInfo {
    pub name: String,
    pub url: String,
    pub private: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub login: String,
    pub active: bool,
    /// Token kept in the system keyring (true) or a plain file (false).
    pub secure: bool,
}

/// One job of a GitHub build, as far as it has got.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JobProgress {
    pub name: String,
    /// "queued", "in_progress" or "completed".
    pub status: String,
    /// "success", "failure", "skipped"… once completed.
    pub conclusion: String,
    /// Steps finished, and how many there are.
    pub done: usize,
    pub steps: usize,
    /// The step it's on.
    pub current: String,
}

/// GitHub's build of a commit, for the countdown.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BuildProgress {
    /// When the build started (seconds since 1970).
    pub started: Option<i64>,
    /// How long this project's recent successful builds took (the median).
    pub typical_secs: Option<u64>,
    pub jobs: Vec<JobProgress>,
    /// Each workflow's usual length, to pass back in next time.
    pub typicals: Vec<(String, u64)>,
}

impl BuildProgress {
    fn elapsed(&self, now: i64) -> Option<u64> {
        Some(now.saturating_sub(self.started?).max(0) as u64)
    }

    /// Steps finished out of all steps, 0 to 1 (a job not started yet counts
    /// as one step to go). None before GitHub lists any jobs.
    pub fn step_fraction(&self) -> Option<f32> {
        if self.jobs.is_empty() {
            return None;
        }
        let (d, t) = self.jobs.iter().fold((0, 0), |(d, t), j| {
            if j.status == "completed" {
                (d + j.steps.max(1), t + j.steps.max(1))
            } else {
                (d + j.done, t + j.steps.max(1))
            }
        });
        Some(if t == 0 { 0.0 } else { d as f32 / t as f32 })
    }

    /// Past the usual length and still going.
    pub fn overdue(&self, now: i64) -> bool {
        match (self.elapsed(now), self.typical_secs) {
            (Some(e), Some(t)) => e >= t && self.step_fraction().is_none_or(|f| f < 0.999),
            _ => false,
        }
    }

    /// Seconds left, roughly: the usual length minus the time so far. Once a
    /// build runs past its usual length, it goes by the steps GitHub has
    /// finished instead (rather than saying "any moment" for minutes). 0
    /// only when every step is done. None without a history to go by.
    pub fn secs_left(&self, now: i64) -> Option<u64> {
        let (elapsed, typical) = (self.elapsed(now)?, self.typical_secs?);
        if elapsed < typical {
            return Some(typical - elapsed);
        }
        let f = self.step_fraction().unwrap_or(0.0);
        if f >= 0.999 {
            return Some(0);
        }
        // Too early in the steps to say: a minute at a time.
        if f < 0.05 {
            return Some(60);
        }
        let est = elapsed as f32 * (1.0 - f) / f;
        Some((est.round() as u64).max(30))
    }

    /// How far along, 0 to 1, by time (or by steps without a history).
    pub fn fraction(&self, now: i64) -> f32 {
        if let (Some(e), Some(left)) = (self.elapsed(now), self.secs_left(now)) {
            if e + left > 0 {
                return (e as f32 / (e + left) as f32).clamp(0.0, 0.99);
            }
        }
        self.step_fraction().unwrap_or(0.0).clamp(0.0, 0.99)
    }
}

/// Parse GitHub's time ("2026-11-27T17:42:10Z") to seconds since 1970.
pub fn parse_time(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|t| t.timestamp())
}

/// The jobs of `gh run view --json jobs`.
pub fn parse_jobs(json: &str) -> Vec<JobProgress> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let mut out = Vec::new();
    for j in v["jobs"].as_array().into_iter().flatten() {
        let steps = j["steps"].as_array().cloned().unwrap_or_default();
        let done = steps
            .iter()
            .filter(|s| s["status"].as_str() == Some("completed"))
            .count();
        let current = steps
            .iter()
            .find(|s| s["status"].as_str() == Some("in_progress"))
            .and_then(|s| s["name"].as_str())
            .unwrap_or("")
            .to_string();
        out.push(JobProgress {
            name: j["name"].as_str().unwrap_or("").to_string(),
            status: j["status"].as_str().unwrap_or("").to_string(),
            conclusion: j["conclusion"].as_str().unwrap_or("").to_string(),
            done,
            steps: steps.len(),
            current,
        });
    }
    out
}

/// A version tag ("v1.2.0", "0.6.0-beta.3") rather than a branch.
pub fn is_tag_ref(head: &str) -> bool {
    crate::re!(r"^v?\d+\.\d+").is_match(head)
}

/// How long a workflow's finished runs took, leaning long (the second
/// longest of the last five), from `gh run list --json
/// createdAt,startedAt,updatedAt,attempt,headBranch` (newest first).
/// - From when each run started, not when it was queued.
/// - First attempts only: a re-run's "updated" time is when it was re-run,
///   so it would count the wait in between.
/// - The same kind of push as this one (`tag_push`): a version tag's run can
///   have jobs a branch push skips (publishing, say). Any kind when there
///   isn't one of the same.
pub fn typical_secs(runs_json: &str, tag_push: bool) -> Option<u64> {
    let runs: Vec<serde_json::Value> = serde_json::from_str(runs_json).unwrap_or_default();
    let length = |r: &serde_json::Value| -> Option<u64> {
        if r["attempt"].as_u64().unwrap_or(1) > 1 {
            return None;
        }
        let a = r["startedAt"]
            .as_str()
            .and_then(parse_time)
            .or_else(|| r["createdAt"].as_str().and_then(parse_time))?;
        let b = parse_time(r["updatedAt"].as_str()?)?;
        (b > a).then_some((b - a) as u64)
    };
    let kind = |r: &serde_json::Value| r["headBranch"].as_str().map(is_tag_ref);
    let same: Vec<u64> = runs
        .iter()
        .filter(|r| kind(r).is_none_or(|t| t == tag_push))
        .filter_map(length)
        .take(5)
        .collect();
    let d = if same.is_empty() {
        runs.iter().filter_map(length).take(5).collect()
    } else {
        same
    };
    crate::state::usual_time(&d)
}

/// How GitHub's build (Actions) for a pushed commit is going.
#[derive(Debug, Clone, PartialEq)]
pub enum Build {
    /// The project has no GitHub build for this commit.
    None,
    Running {
        url: String,
    },
    Passed {
        url: String,
    },
    Failed {
        url: String,
        /// "job (step)": where it failed.
        step: String,
        /// The end of the failed step's log.
        log: String,
    },
    /// Someone cancelled it on GitHub (nothing failed, nothing still runs).
    Cancelled {
        url: String,
    },
    /// StowLock stopped following it without an answer (GitHub kept failing
    /// to reply, or it ran for hours): not known to be running any more.
    Lost {
        url: String,
        why: String,
    },
}

impl Build {
    /// GitHub has said how it ended (passed, failed, cancelled), or StowLock
    /// stopped following it: nothing more will come of asking again.
    pub fn finished(&self) -> bool {
        matches!(
            self,
            Build::Passed { .. }
                | Build::Failed { .. }
                | Build::Cancelled { .. }
                | Build::Lost { .. }
        )
    }

    /// Still worth following after StowLock restarts: it may be running, or
    /// StowLock lost track of it before it ended.
    pub fn worth_following(&self) -> bool {
        matches!(self, Build::Running { .. } | Build::Lost { .. })
    }
}

#[derive(Debug, PartialEq)]
pub enum RunsState {
    None,
    Running(String),
    Passed(String),
    Failed(String),
    Cancelled(String),
}

/// Overall state of a commit's GitHub runs, and the id of a failed run.
pub fn summarize_runs(runs: &[serde_json::Value]) -> (RunsState, Option<u64>) {
    if runs.is_empty() {
        return (RunsState::None, None);
    }
    let url = |r: &serde_json::Value| r["url"].as_str().unwrap_or("").to_string();
    if let Some(r) = runs.iter().find(|r| {
        matches!(
            r["conclusion"].as_str(),
            Some("failure") | Some("timed_out") | Some("startup_failure")
        )
    }) {
        return (RunsState::Failed(url(r)), r["databaseId"].as_u64());
    }
    if let Some(r) = runs
        .iter()
        .find(|r| r["status"].as_str() != Some("completed"))
    {
        return (RunsState::Running(url(r)), None);
    }
    // All finished, none failed: cancelled ones mean it didn't finish.
    if let Some(r) = runs
        .iter()
        .find(|r| r["conclusion"].as_str() == Some("cancelled"))
    {
        return (RunsState::Cancelled(url(r)), None);
    }
    (RunsState::Passed(url(&runs[0])), None)
}

/// "job (step)" for the first failed step in `gh run view --json jobs`.
/// Where a build failed: "job (step)", and how many other jobs failed too
/// ("Debian 13 (Run the tests), and 1 other job").
pub fn failed_step(jobs_json: &str) -> Option<String> {
    let all = failed_steps(jobs_json);
    let first = all.first()?.1.clone();
    Some(match all.len() {
        1 => first,
        2 => format!("{first}, and 1 other job"),
        n => format!("{first}, and {} other jobs", n - 1),
    })
}

/// Every failed job: its name, and "job (step)".
pub fn failed_steps(jobs_json: &str) -> Vec<(String, String)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(jobs_json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for job in v["jobs"].as_array().into_iter().flatten() {
        if job["conclusion"].as_str() != Some("failure") {
            continue;
        }
        let name = job["name"].as_str().unwrap_or("job");
        let step = job["steps"]
            .as_array()
            .and_then(|st| {
                st.iter()
                    .find(|x| x["conclusion"].as_str() == Some("failure"))
            })
            .and_then(|x| x["name"].as_str());
        out.push((
            name.to_string(),
            match step {
                Some(st) => format!("{name} ({st})"),
                None => name.to_string(),
            },
        ));
    }
    out
}

/// The end of each failed job's log (`gh run view --log-failed`: lines of
/// "job, step, time and text" split by tabs), each under its job's name, so
/// one job's lines aren't shown as another's. Up to three jobs, 60 lines in
/// all.
pub fn failed_log_tails(log: &str, jobs: &[String]) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let of = |job: &str| -> Vec<&str> {
        lines
            .iter()
            .copied()
            .filter(|l| l.split('\t').next() == Some(job))
            .collect()
    };
    let shown: Vec<(&String, Vec<&str>)> = jobs
        .iter()
        .map(|j| (j, of(j)))
        .filter(|(_, l)| !l.is_empty())
        .take(3)
        .collect();
    if shown.is_empty() {
        // Not split by job: just its end.
        let start = lines.len().saturating_sub(60);
        return lines[start..].join("\n");
    }
    if shown.len() == 1 {
        let l = &shown[0].1;
        return l[l.len().saturating_sub(60)..].join("\n");
    }
    let each = 60 / shown.len();
    let mut out = Vec::new();
    for (job, l) in shown {
        out.push(format!("== {job}"));
        out.extend(
            l[l.len().saturating_sub(each)..]
                .iter()
                .map(|s| s.to_string()),
        );
    }
    out.join("\n")
}

/// The run number in a GitHub Actions run address
/// (https://github.com/o/r/actions/runs/123…).
pub fn run_id(url: &str) -> Option<String> {
    let rest = url.split("/runs/").nth(1)?;
    let id: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    (!id.is_empty()).then_some(id)
}

/// A failure GitHub's machine had, rather than the project: a download or
/// network problem. Re-running usually fixes these.
pub fn looks_transient(log: &str) -> bool {
    const SIGNS: [&str; 14] = [
        "could not resolve host",
        "temporary failure in name resolution",
        "connection timed out",
        "connection reset",
        "etimedout",
        "econnreset",
        "502 bad gateway",
        "503 service unavailable",
        "504 gateway",
        "failed to fetch",
        "hash sum mismatch",
        "unable to connect",
        "rate limit",
        "the operation was canceled",
    ];
    let l = log.to_ascii_lowercase();
    SIGNS.iter().any(|s| l.contains(s))
}

pub trait GitHubApi: Send + Sync {
    fn login(&self) -> Res<String>;
    fn orgs(&self) -> Vec<String>;
    fn accounts(&self) -> Vec<Account>;
    fn list_repos(&self, owner: &str) -> Res<Vec<RepoInfo>>;
    fn repo_exists(&self, owner: &str, slug: &str) -> Res<bool>;
    fn default_branch(&self, owner: &str, slug: &str) -> Res<String>;
    fn clone_repo(&self, owner: &str, slug: &str, dest: &Path, log: &Logger) -> Res<()>;
    fn create_repo(
        &self,
        dir: &Path,
        owner: &str,
        slug: &str,
        private: bool,
        description: &str,
        log: &Logger,
    ) -> Res<()>;
    fn add_topics(&self, owner: &str, slug: &str, topics: &[String], log: &Logger) -> Res<()>;
    fn create_release(
        &self,
        owner: &str,
        slug: &str,
        tag: &str,
        prerelease: bool,
        notes: Option<&str>,
        log: &Logger,
    ) -> Res<()>;
    /// Delete a release and its tag on GitHub (the code stays).
    fn delete_release(&self, owner: &str, slug: &str, tag: &str, log: &Logger) -> Res<()>;
    /// GitHub's build status for a pushed commit.
    fn build_status(&self, owner: &str, slug: &str, commit: &str) -> Res<Build>;
    /// Re-run only the failed jobs of a run (its web address, from Build::Failed).
    fn rerun_failed(&self, owner: &str, slug: &str, run_url: &str) -> Res<()>;
    /// How far GitHub's build of a commit has got: each job's step, and how
    /// long the same workflows usually take (for the countdown). A
    /// workflow's usual time doesn't change while a build runs: pass the
    /// ones already known back in (`known`), and only a workflow that has
    /// just appeared (a release workflow starting a little later) is looked
    /// up.
    fn build_progress(
        &self,
        _owner: &str,
        _slug: &str,
        _commit: &str,
        _known: &std::collections::HashMap<String, u64>,
    ) -> Res<BuildProgress> {
        Ok(BuildProgress::default())
    }

    fn repo_url(&self, owner: &str, slug: &str) -> String {
        format!("https://github.com/{owner}/{slug}")
    }
}

// ---------------------------------------------------------------- real (gh)

pub struct RealGh;

fn gh(args: &[&str]) -> proc::Output {
    proc::run("gh", args, &Opts::default_timeout())
}

fn gh_logged(args: &[&str], opts: &Opts, log: &Logger, stage: &str) -> Res<proc::Output> {
    let o = proc::run("gh", args, opts);
    log.command(stage, &o);
    if o.ok() {
        Ok(o)
    } else {
        Err(o.combined())
    }
}

/// Parse `gh auth status` text into accounts.
pub fn parse_auth_status(text: &str) -> Vec<Account> {
    let mut accounts: Vec<Account> = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        let rest = if let Some(i) = l.find("Logged in to github.com account ") {
            &l[i + "Logged in to github.com account ".len()..]
        } else if let Some(i) = l.find("Logged in to github.com as ") {
            &l[i + "Logged in to github.com as ".len()..]
        } else {
            if l.contains("Active account: true") {
                if let Some(a) = accounts.last_mut() {
                    a.active = true;
                }
            }
            continue;
        };
        let login = rest.split_whitespace().next().unwrap_or("").to_string();
        if login.is_empty() {
            continue;
        }
        let secure = rest.contains("(keyring)");
        accounts.push(Account {
            login,
            active: false,
            secure,
        });
    }
    if accounts.len() == 1 {
        accounts[0].active = true;
    }
    accounts
}

impl GitHubApi for RealGh {
    fn login(&self) -> Res<String> {
        let o = gh(&["api", "user", "--jq", ".login"]);
        if o.ok() && !o.stdout_trim().is_empty() {
            Ok(o.stdout_trim())
        } else {
            Err(o.combined())
        }
    }

    fn orgs(&self) -> Vec<String> {
        let o = gh(&["api", "user/orgs", "--jq", ".[].login"]);
        o.stdout
            .lines()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    fn accounts(&self) -> Vec<Account> {
        let o = gh(&["auth", "status", "--hostname", "github.com"]);
        parse_auth_status(&o.combined())
    }

    fn list_repos(&self, owner: &str) -> Res<Vec<RepoInfo>> {
        let o = gh(&[
            "repo",
            "list",
            owner,
            "--limit",
            "1000",
            "--json",
            "name,url,isPrivate",
        ]);
        if !o.ok() {
            return Err(o.combined());
        }
        let v: serde_json::Value = serde_json::from_str(&o.stdout).ctx("reading repo list")?;
        Ok(v.as_array()
            .map(|a| {
                a.iter()
                    .map(|r| RepoInfo {
                        name: r["name"].as_str().unwrap_or("").to_string(),
                        url: r["url"].as_str().unwrap_or("").to_string(),
                        private: r["isPrivate"].as_bool().unwrap_or(true),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    fn repo_exists(&self, owner: &str, slug: &str) -> Res<bool> {
        let o = gh(&["repo", "view", &format!("{owner}/{slug}"), "--json", "name"]);
        if o.ok() {
            return Ok(true);
        }
        let t = o.combined();
        if t.contains("Could not resolve to a Repository")
            || t.contains("Not Found")
            || t.contains("404")
        {
            Ok(false)
        } else {
            Err(t)
        }
    }

    fn default_branch(&self, owner: &str, slug: &str) -> Res<String> {
        let o = gh(&[
            "repo",
            "view",
            &format!("{owner}/{slug}"),
            "--json",
            "defaultBranchRef",
            "--jq",
            ".defaultBranchRef.name",
        ]);
        if o.ok() && !o.stdout_trim().is_empty() {
            Ok(o.stdout_trim())
        } else {
            Err(o.combined())
        }
    }

    fn clone_repo(&self, owner: &str, slug: &str, dest: &Path, log: &Logger) -> Res<()> {
        let d = dest.display().to_string();
        gh_logged(
            &["repo", "clone", &format!("{owner}/{slug}"), &d],
            &Opts::default_timeout().with_timeout(600),
            log,
            "clone",
        )
        .map(|_| ())
    }

    fn create_repo(
        &self,
        dir: &Path,
        owner: &str,
        slug: &str,
        private: bool,
        description: &str,
        log: &Logger,
    ) -> Res<()> {
        let vis = if private { "--private" } else { "--public" };
        let name = format!("{owner}/{slug}");
        let args = [
            "repo",
            "create",
            name.as_str(),
            vis,
            "--description",
            description,
            "--source=.",
            "--remote=origin",
            "--push",
        ];
        gh_logged(&args, &Opts::in_dir(dir).with_timeout(600), log, "push").map(|_| ())
    }

    fn add_topics(&self, owner: &str, slug: &str, topics: &[String], log: &Logger) -> Res<()> {
        if topics.is_empty() {
            return Ok(());
        }
        let joined = topics.join(",");
        gh_logged(
            &[
                "repo",
                "edit",
                &format!("{owner}/{slug}"),
                "--add-topic",
                &joined,
            ],
            &Opts::default_timeout(),
            log,
            "topics",
        )
        .map(|_| ())
    }

    fn create_release(
        &self,
        owner: &str,
        slug: &str,
        tag: &str,
        prerelease: bool,
        notes: Option<&str>,
        log: &Logger,
    ) -> Res<()> {
        let repo = format!("{owner}/{slug}");
        // The project's own CHANGELOG notes when there are some, otherwise
        // GitHub's generated list of changes.
        let notes_file = match notes {
            Some(n) => {
                let f = tempfile::NamedTempFile::new().ctx("writing the release notes")?;
                std::fs::write(f.path(), n).ctx("writing the release notes")?;
                Some(f)
            }
            None => None,
        };
        let notes_path = notes_file.as_ref().map(|f| f.path().display().to_string());
        let mut args = vec![
            "release",
            "create",
            tag,
            "-R",
            repo.as_str(),
            "--verify-tag",
        ];
        match &notes_path {
            Some(p) => {
                args.push("--notes-file");
                args.push(p.as_str());
            }
            None => args.push("--generate-notes"),
        }
        if prerelease {
            args.push("--prerelease");
        }
        gh_logged(
            &args,
            &Opts::default_timeout().with_timeout(300),
            log,
            "release",
        )
        .map(|_| ())
    }

    fn delete_release(&self, owner: &str, slug: &str, tag: &str, log: &Logger) -> Res<()> {
        let repo = format!("{owner}/{slug}");
        match gh_logged(
            &[
                "release",
                "delete",
                tag,
                "-R",
                &repo,
                "--cleanup-tag",
                "--yes",
            ],
            &Opts::default_timeout().with_timeout(60),
            log,
            "release",
        ) {
            Ok(_) => Ok(()),
            // No release (only a tag): delete the tag itself.
            Err(e) if e.to_ascii_lowercase().contains("not found") => {
                let o = gh(&[
                    "api",
                    "-X",
                    "DELETE",
                    &format!("repos/{repo}/git/refs/tags/{tag}"),
                ]);
                if o.ok() || o.combined().contains("Reference does not exist") {
                    Ok(())
                } else {
                    Err(o.combined())
                }
            }
            Err(e) => Err(e),
        }
    }

    fn rerun_failed(&self, owner: &str, slug: &str, run_url: &str) -> Res<()> {
        let id = run_id(run_url).ok_or("StowLock couldn't tell which GitHub run to re-run.")?;
        let o = gh(&[
            "run",
            "rerun",
            &id,
            "--failed",
            "-R",
            &format!("{owner}/{slug}"),
        ]);
        if o.ok() {
            Ok(())
        } else {
            Err(format!(
                "GitHub didn't start the re-run: {}",
                o.combined().trim()
            ))
        }
    }

    fn build_progress(
        &self,
        owner: &str,
        slug: &str,
        commit: &str,
        known: &std::collections::HashMap<String, u64>,
    ) -> Res<BuildProgress> {
        let repo = format!("{owner}/{slug}");
        let o = gh(&[
            "run",
            "list",
            "-R",
            &repo,
            "--commit",
            commit,
            "--limit",
            "20",
            "--json",
            "databaseId,status,createdAt,startedAt,headBranch,workflowName",
        ]);
        if !o.ok() {
            return Err(o.combined());
        }
        let runs: Vec<serde_json::Value> = serde_json::from_str(&o.stdout).unwrap_or_default();
        let mut p = BuildProgress::default();
        let mut typical = Vec::new();
        // A version tag's push (its runs carry the tag as their branch).
        let tag_push = runs
            .iter()
            .any(|r| r["headBranch"].as_str().is_some_and(is_tag_ref));
        let kind = if tag_push { "tag" } else { "branch" };
        for r in &runs {
            // From when the current attempt started (a re-run starts its own
            // clock), not from when the first was queued.
            if let Some(t) = r["startedAt"]
                .as_str()
                .and_then(parse_time)
                .or_else(|| r["createdAt"].as_str().and_then(parse_time))
            {
                p.started = Some(p.started.map_or(t, |s: i64| s.min(t)));
            }
            if let Some(id) = r["databaseId"].as_u64() {
                let jobs = gh(&[
                    "run",
                    "view",
                    &id.to_string(),
                    "-R",
                    &repo,
                    "--json",
                    "jobs",
                ]);
                if jobs.ok() {
                    p.jobs.extend(parse_jobs(&jobs.stdout));
                }
            }
            // How long this workflow usually takes, from its last successful
            // runs (looked up once per workflow).
            let key = |n: &str| format!("{n} ({kind})");
            if let Some(&t) = r["workflowName"].as_str().and_then(|n| known.get(&key(n))) {
                typical.push(t);
                p.typicals
                    .push((key(r["workflowName"].as_str().unwrap_or("")), t));
            } else if let Some(name) = r["workflowName"].as_str() {
                let past = gh(&[
                    "run",
                    "list",
                    "-R",
                    &repo,
                    "--workflow",
                    name,
                    "--status",
                    "success",
                    "--limit",
                    "20",
                    "--json",
                    "createdAt,startedAt,updatedAt,attempt,headBranch",
                ]);
                if let Some(t) = past
                    .ok()
                    .then(|| typical_secs(&past.stdout, tag_push))
                    .flatten()
                {
                    typical.push(t);
                    p.typicals.push((key(name), t));
                }
            }
        }
        // Workflows run side by side: the longest one sets the time.
        p.typical_secs = typical.into_iter().max();
        Ok(p)
    }

    fn build_status(&self, owner: &str, slug: &str, commit: &str) -> Res<Build> {
        let repo = format!("{owner}/{slug}");
        let o = gh(&[
            "run",
            "list",
            "-R",
            &repo,
            "--commit",
            commit,
            "--limit",
            "20",
            "--json",
            "databaseId,status,conclusion,url,workflowName",
        ]);
        if !o.ok() {
            return Err(o.combined());
        }
        let runs: Vec<serde_json::Value> = serde_json::from_str(&o.stdout).unwrap_or_default();
        Ok(match summarize_runs(&runs) {
            (RunsState::None, _) => Build::None,
            (RunsState::Running(url), _) => Build::Running { url },
            (RunsState::Passed(url), _) => Build::Passed { url },
            (RunsState::Cancelled(url), _) => Build::Cancelled { url },
            (RunsState::Failed(url), id) => {
                let (step, log) = match id {
                    Some(id) => {
                        let id = id.to_string();
                        let jobs = gh(&["run", "view", &id, "-R", &repo, "--json", "jobs"]);
                        let log = gh(&["run", "view", &id, "-R", &repo, "--log-failed"]);
                        let names: Vec<String> = failed_steps(&jobs.stdout)
                            .into_iter()
                            .map(|(j, _)| j)
                            .collect();
                        (
                            failed_step(&jobs.stdout).unwrap_or_else(|| "a step".into()),
                            failed_log_tails(&log.stdout, &names),
                        )
                    }
                    None => ("a step".into(), String::new()),
                };
                Build::Failed { url, step, log }
            }
        })
    }
}

// ---------------------------------------------------------------- fake

/// Bare git repos under a folder stand in for GitHub.
pub struct FakeGh {
    pub root: PathBuf,
    pub user: String,
}

impl FakeGh {
    pub fn new(root: &Path) -> Self {
        FakeGh {
            root: root.to_path_buf(),
            user: "selftest-user".into(),
        }
    }
    pub fn bare(&self, owner: &str, slug: &str) -> PathBuf {
        self.root.join(owner).join(format!("{slug}.git"))
    }
    pub fn releases(&self, owner: &str, slug: &str) -> Vec<(String, bool)> {
        let p = self.bare(owner, slug).join("stowlock-releases.json");
        let v: Vec<(String, bool)> = std::fs::read_to_string(p)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        v
    }
}

impl GitHubApi for FakeGh {
    fn login(&self) -> Res<String> {
        Ok(self.user.clone())
    }
    fn orgs(&self) -> Vec<String> {
        vec!["selftest-org".into()]
    }
    fn accounts(&self) -> Vec<Account> {
        vec![Account {
            login: self.user.clone(),
            active: true,
            secure: true,
        }]
    }
    fn list_repos(&self, owner: &str) -> Res<Vec<RepoInfo>> {
        let dir = self.root.join(owner);
        let mut v = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if let Some(name) = n.strip_suffix(".git") {
                    v.push(RepoInfo {
                        name: name.into(),
                        url: e.path().display().to_string(),
                        private: true,
                    });
                }
            }
        }
        Ok(v)
    }
    fn repo_exists(&self, owner: &str, slug: &str) -> Res<bool> {
        Ok(self.bare(owner, slug).exists())
    }
    fn default_branch(&self, owner: &str, slug: &str) -> Res<String> {
        let o = git::git_bare(
            &self.bare(owner, slug),
            &["symbolic-ref", "--short", "HEAD"],
        );
        if o.ok() {
            Ok(o.stdout_trim())
        } else {
            Err(o.combined())
        }
    }
    fn clone_repo(&self, owner: &str, slug: &str, dest: &Path, log: &Logger) -> Res<()> {
        let src = self.bare(owner, slug).display().to_string();
        let parent = dest.parent().unwrap_or(Path::new("/"));
        git::git_ok(
            parent,
            &["clone", &src, &dest.display().to_string()],
            log,
            "clone",
        )
        .map(|_| ())
    }
    fn create_repo(
        &self,
        dir: &Path,
        owner: &str,
        slug: &str,
        _private: bool,
        _description: &str,
        log: &Logger,
    ) -> Res<()> {
        let bare = self.bare(owner, slug);
        std::fs::create_dir_all(&bare).ctx("creating fake remote")?;
        git::git_ok(&bare, &["init", "--bare", "-b", "main"], log, "push")?;
        let url = bare.display().to_string();
        git::git_ok(dir, &["remote", "add", "origin", &url], log, "push")?;
        let branch = git::current_branch(dir).unwrap_or_else(|| "main".into());
        git::git_ok(dir, &["push", "-u", "origin", &branch], log, "push")?;
        Ok(())
    }
    fn add_topics(&self, owner: &str, slug: &str, topics: &[String], _log: &Logger) -> Res<()> {
        std::fs::write(
            self.bare(owner, slug).join("stowlock-topics.txt"),
            topics.join(","),
        )
        .ctx("topics")
    }
    fn create_release(
        &self,
        owner: &str,
        slug: &str,
        tag: &str,
        prerelease: bool,
        notes: Option<&str>,
        _log: &Logger,
    ) -> Res<()> {
        // Tests make GitHub fail release creation by leaving this file.
        if let Ok(why) = std::fs::read_to_string(self.root.join("fail-release")) {
            return Err(why);
        }
        if let Some(n) = notes {
            std::fs::write(
                self.bare(owner, slug)
                    .join(format!("stowlock-notes-{tag}.md")),
                n,
            )
            .ctx("release notes")?;
        }
        let mut v = self.releases(owner, slug);
        v.push((tag.to_string(), prerelease));
        std::fs::write(
            self.bare(owner, slug).join("stowlock-releases.json"),
            serde_json::to_string(&v).unwrap(),
        )
        .ctx("release")
    }
    fn repo_url(&self, owner: &str, slug: &str) -> String {
        self.bare(owner, slug).display().to_string()
    }

    fn delete_release(&self, owner: &str, slug: &str, tag: &str, _log: &Logger) -> Res<()> {
        let mut v = self.releases(owner, slug);
        v.retain(|(t, _)| t != tag);
        std::fs::write(
            self.bare(owner, slug).join("stowlock-releases.json"),
            serde_json::to_string(&v).unwrap_or_default(),
        )
        .ctx("releases")?;
        let _ = git::git_bare(&self.bare(owner, slug), &["tag", "-d", tag]);
        Ok(())
    }

    /// Tests put the result of a re-run in `<root>/rerun.json` (same shape as
    /// build.json); re-running makes it the build result.
    fn rerun_failed(&self, _owner: &str, _slug: &str, _run_url: &str) -> Res<()> {
        match std::fs::read(self.root.join("rerun.json")) {
            Ok(b) => std::fs::write(self.root.join("build.json"), b).map_err(|e| e.to_string()),
            Err(_) => Err("GitHub didn't start the re-run (test)".into()),
        }
    }

    /// Tests set the progress in `<root>/progress.json` as
    /// {"started":<secs>,"typical":<secs>,"jobs":<gh run view --json jobs>}.
    fn build_progress(
        &self,
        _owner: &str,
        _slug: &str,
        _commit: &str,
        _known: &std::collections::HashMap<String, u64>,
    ) -> Res<BuildProgress> {
        let Ok(t) = std::fs::read_to_string(self.root.join("progress.json")) else {
            return Ok(BuildProgress::default());
        };
        let v: serde_json::Value = serde_json::from_str(&t).map_err(|e| e.to_string())?;
        Ok(BuildProgress {
            started: v["started"].as_i64(),
            typical_secs: v["typical"].as_u64(),
            jobs: parse_jobs(&v["jobs"].to_string()),
            typicals: Vec::new(),
        })
    }

    /// Tests set the build result in `<root>/build.json` as
    /// {"state":"passed"|"running"|"failed","step":"…","log":"…"}.
    fn build_status(&self, _owner: &str, _slug: &str, _commit: &str) -> Res<Build> {
        let Ok(t) = std::fs::read_to_string(self.root.join("build.json")) else {
            return Ok(Build::None);
        };
        let v: serde_json::Value = serde_json::from_str(&t).map_err(|e| e.to_string())?;
        let url = "https://github.com/test/build/1".to_string();
        Ok(match v["state"].as_str() {
            Some("passed") => Build::Passed { url },
            Some("running") => Build::Running { url },
            Some("cancelled") => Build::Cancelled { url },
            Some("failed") => Build::Failed {
                url,
                step: v["step"].as_str().unwrap_or("a step").into(),
                log: v["log"].as_str().unwrap_or("").into(),
            },
            _ => Build::None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_builds_are_over() {
        let u = || "u".to_string();
        assert!(Build::Passed { url: u() }.finished());
        assert!(Build::Cancelled { url: u() }.finished());
        assert!(Build::Lost { url: u(), why: u() }.finished());
        assert!(!Build::Running { url: u() }.finished());
        assert!(!Build::None.finished());
        assert!(Build::Running { url: u() }.worth_following());
        assert!(Build::Lost { url: u(), why: u() }.worth_following());
        assert!(!Build::Passed { url: u() }.worth_following());
    }

    #[test]
    fn a_cancelled_build_is_not_a_passed_one() {
        let runs = |j: &str| serde_json::from_str::<Vec<serde_json::Value>>(j).unwrap();
        let (st, _) = summarize_runs(&runs(
            r#"[{"status":"completed","conclusion":"success","url":"u1"},{"status":"completed","conclusion":"cancelled","url":"u2"}]"#,
        ));
        assert_eq!(st, RunsState::Cancelled("u2".into()));
        // One cancelled while another still runs: still building.
        let (st, _) = summarize_runs(&runs(
            r#"[{"status":"in_progress","conclusion":"","url":"u1"},{"status":"completed","conclusion":"cancelled","url":"u2"}]"#,
        ));
        assert_eq!(st, RunsState::Running("u1".into()));
        // A failure says more than a cancel.
        let (st, _) = summarize_runs(&runs(
            r#"[{"status":"completed","conclusion":"cancelled","url":"u2"},{"status":"completed","conclusion":"failure","url":"u3","databaseId":7}]"#,
        ));
        assert_eq!(st, RunsState::Failed("u3".into()));
    }

    #[test]
    fn a_builds_usual_length_leaves_out_queues_reruns_and_other_pushes() {
        // Newest first. A branch push's runs are quick (no publishing).
        let past = r#"[
            {"headBranch":"main","attempt":1,"createdAt":"2026-12-08T10:00:00Z","startedAt":"2026-12-08T10:00:05Z","updatedAt":"2026-12-08T10:04:05Z"},
            {"headBranch":"v0.1.0-beta.48","attempt":1,"createdAt":"2026-12-08T09:00:00Z","startedAt":"2026-12-08T09:03:00Z","updatedAt":"2026-12-08T09:13:00Z"},
            {"headBranch":"v0.1.0-beta.47","attempt":2,"createdAt":"2026-12-07T09:00:00Z","startedAt":"2026-12-07T09:40:00Z","updatedAt":"2026-12-07T09:50:00Z"},
            {"headBranch":"v0.1.0-beta.46","attempt":1,"createdAt":"2026-12-06T09:00:00Z","startedAt":"2026-12-06T09:00:00Z","updatedAt":"2026-12-06T09:12:00Z"},
            {"headBranch":"main","attempt":1,"createdAt":"2026-12-05T09:00:00Z","startedAt":"2026-12-05T09:00:00Z","updatedAt":"2026-12-05T09:05:00Z"}
        ]"#;
        // A tag push: the tag runs only (10 and 12 minutes; the re-run is
        // left out; the 3 minutes in the queue don't count): the longer, 12.
        assert_eq!(typical_secs(past, true), Some(12 * 60));
        // A branch push: the branch runs (4 and 5 minutes): 5.
        assert_eq!(typical_secs(past, false), Some(5 * 60));
        // Nothing of the same kind: any.
        let only_main = r#"[{"headBranch":"main","createdAt":"2026-12-05T09:00:00Z","updatedAt":"2026-12-05T09:05:00Z"}]"#;
        assert_eq!(typical_secs(only_main, true), Some(5 * 60));
        assert!(is_tag_ref("v1.2.0") && is_tag_ref("0.6.0-beta.3") && !is_tag_ref("main"));
    }

    #[test]
    fn the_countdown_comes_from_past_builds_and_the_current_steps() {
        let past = r#"[{"createdAt":"2026-11-27T10:00:00Z","updatedAt":"2026-11-27T10:09:00Z"},
            {"createdAt":"2026-11-26T10:00:00Z","updatedAt":"2026-11-26T10:11:00Z"},
            {"createdAt":"2026-11-25T10:00:00Z","updatedAt":"2026-11-25T10:10:00Z"}]"#;
        // Leaning long: of three, the longest (11 minutes).
        assert_eq!(typical_secs(past, false), Some(660));
        assert_eq!(typical_secs("[]", false), None);
        let jobs = r#"{"jobs":[{"name":"Tests (Arch)","status":"in_progress","conclusion":"","steps":[
            {"name":"Set up","status":"completed"},{"name":"cargo test","status":"in_progress"},{"name":"Build","status":"queued"}]}]}"#;
        let j = parse_jobs(jobs);
        assert_eq!(j[0].done, 1);
        assert_eq!(j[0].steps, 3);
        assert_eq!(j[0].current, "cargo test");
        let start = parse_time("2026-11-27T17:42:00Z").unwrap();
        let p = BuildProgress {
            started: Some(start),
            typical_secs: Some(600),
            jobs: j,
            typicals: Vec::new(),
        };
        assert_eq!(p.secs_left(start + 372), Some(228));
        assert!((p.fraction(start + 300) - 0.5).abs() < 0.01);
        // Past the usual 10 minutes with 1 of 3 steps done: it goes by the
        // steps (15 min so far, so about 30 more), not "any moment".
        assert!(p.overdue(start + 900));
        assert_eq!(p.secs_left(start + 900), Some(1800));
        assert!(p.fraction(start + 900) < 0.4);
        // Every step done: any moment now.
        let mut all = p.clone();
        all.jobs[0].status = "completed".into();
        assert_eq!(all.secs_left(start + 900), Some(0));
        assert!(!all.overdue(start + 900));
        let no_history = BuildProgress {
            typical_secs: None,
            ..p
        };
        assert_eq!(no_history.secs_left(start), None);
    }

    #[test]
    fn parses_new_and_old_auth_status() {
        let new = "github.com\n  ✓ Logged in to github.com account Matt-B-007 (keyring)\n  - Active account: true\n  - Git operations protocol: https\n  ✓ Logged in to github.com account work-acct (/home/u/.config/gh/hosts.yml)\n  - Active account: false\n";
        let a = parse_auth_status(new);
        assert_eq!(a.len(), 2);
        assert_eq!(
            a[0],
            Account {
                login: "Matt-B-007".into(),
                active: true,
                secure: true
            }
        );
        assert!(!a[1].secure && !a[1].active);
        let old =
            "github.com\n  ✓ Logged in to github.com as octo (/home/u/.config/gh/hosts.yml)\n";
        let b = parse_auth_status(old);
        assert_eq!(b[0].login, "octo");
        assert!(b[0].active && !b[0].secure);
        assert!(parse_auth_status("You are not logged into any GitHub hosts.").is_empty());
    }
}

#[cfg(test)]
mod build_tests {
    use super::*;

    #[test]
    fn summarises_a_commits_runs() {
        let j = |s: &str| -> Vec<serde_json::Value> { serde_json::from_str(s).unwrap() };
        assert_eq!(summarize_runs(&[]).0, RunsState::None);
        let running = j(
            r#"[{"status":"in_progress","conclusion":"","url":"u1"},{"status":"completed","conclusion":"success","url":"u2"}]"#,
        );
        assert_eq!(summarize_runs(&running).0, RunsState::Running("u1".into()));
        let failed = j(
            r#"[{"status":"in_progress","conclusion":"","url":"u1"},{"status":"completed","conclusion":"failure","url":"u3","databaseId":42}]"#,
        );
        assert_eq!(
            summarize_runs(&failed),
            (RunsState::Failed("u3".into()), Some(42))
        );
        let ok = j(
            r#"[{"status":"completed","conclusion":"success","url":"u2"},{"status":"completed","conclusion":"skipped","url":"u4"}]"#,
        );
        assert_eq!(summarize_runs(&ok).0, RunsState::Passed("u2".into()));
    }

    #[test]
    fn several_failed_jobs_are_each_named_with_their_own_lines() {
        let jobs = r#"{"jobs":[
            {"name":"Debian 13","conclusion":"failure","steps":[{"name":"PipeWire","conclusion":"failure"}]},
            {"name":"Ubuntu 24.04","conclusion":"success","steps":[]},
            {"name":"Fedora","conclusion":"failure","steps":[{"name":"PipeWire","conclusion":"failure"}]}]}"#;
        assert_eq!(
            failed_step(jobs).as_deref(),
            Some("Debian 13 (PipeWire), and 1 other job")
        );
        let log = "Debian 13\tPipeWire\t2026-12-13T09:30:00Z FAILED: the old WirePlumber did not stop\nFedora\tPipeWire\t2026-12-13T09:30:01Z FAILED: something else";
        let names: Vec<String> = failed_steps(jobs).into_iter().map(|(j, _)| j).collect();
        let t = failed_log_tails(log, &names);
        let debian = t.find("== Debian 13").unwrap();
        let fedora = t.find("== Fedora").unwrap();
        assert!(
            debian < t.find("did not stop").unwrap() && t.find("did not stop").unwrap() < fedora,
            "{t}"
        );
        assert!(t.find("something else").unwrap() > fedora, "{t}");
        // One job: as before, no heading.
        let one = failed_log_tails(
            "Debian 13\tx\tt a\nDebian 13\tx\tt b",
            &["Debian 13".to_string()],
        );
        assert_eq!(one, "Debian 13\tx\tt a\nDebian 13\tx\tt b");
    }

    #[test]
    fn names_the_failed_step() {
        let jobs = r#"{"jobs":[{"name":"test","conclusion":"success","steps":[]},
            {"name":"arch","conclusion":"failure","steps":[{"name":"Install tools","conclusion":"success"},{"name":"cargo test --locked","conclusion":"failure"}]}]}"#;
        assert_eq!(
            failed_step(jobs).as_deref(),
            Some("arch (cargo test --locked)")
        );
        assert_eq!(failed_step("{}"), None);
    }

    #[test]
    fn reads_run_numbers_and_spots_network_failures() {
        assert_eq!(
            run_id("https://github.com/o/r/actions/runs/123456789/job/42").as_deref(),
            Some("123456789")
        );
        assert_eq!(run_id("https://github.com/o/r"), None);
        assert!(looks_transient(
            "E: Failed to fetch http://azure.archive.ubuntu.com/... 503 Service Unavailable"
        ));
        assert!(!looks_transient("test x ... FAILED\nassertion failed"));
    }
}
