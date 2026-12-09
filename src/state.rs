// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-project app state (`projects.json`). Never written into a project.

use crate::config::AppPaths;
use crate::util::{self, Res};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Status {
    #[default]
    Unknown,
    Staged,
    Pushed,
    Archived,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProjectState {
    pub status: Status,
    pub run_command: Option<String>,
    pub source_zip: Option<String>,
    pub last_tag: Option<String>,
    pub last_channel: Option<String>,
    pub owner: Option<String>,
    /// Secret-scan hits the user marked "Not a secret" (hit ids).
    pub not_secret: Vec<String>,
    /// Pass the full environment to Run and tests (off by default).
    pub pass_env: bool,
    /// "Keep it" was chosen for a folder whose repo was deleted on GitHub.
    pub keep_without_github: bool,
    /// How long each check job took the last time it passed (seconds), for
    /// the countdown while the checks run.
    pub check_secs: BTreeMap<String, u64>,
    /// The last few passing times of each job (oldest first), so one odd run
    /// (a fast one after a small change, a slow one downloading) doesn't set
    /// the next countdown on its own.
    pub check_history: BTreeMap<String, Vec<u64>>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProjectsState {
    pub projects: BTreeMap<String, ProjectState>,
}

impl ProjectsState {
    pub fn load(paths: &AppPaths) -> Self {
        util::read_json_or_default(&paths.projects_file())
    }

    pub fn save(&self, paths: &AppPaths) -> Res<()> {
        util::ensure_private_dir(&paths.state_dir)?;
        util::write_json(&paths.projects_file(), self)
    }

    pub fn get(&self, slug: &str) -> ProjectState {
        self.projects.get(slug).cloned().unwrap_or_default()
    }

    /// True when StowLock staged this project and it hasn't been pushed since,
    /// so any loose files in its folder are StowLock's own work.
    pub fn staged_not_pushed(&self, slug: &str) -> bool {
        self.projects
            .iter()
            .find(|(k, _)| k.as_str() == slug)
            .or_else(|| {
                self.projects
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(slug))
            })
            .map(|(_, p)| p.status == Status::Staged)
            .unwrap_or(false)
    }

    /// Load, change one project, save. Safe to call from worker threads.
    pub fn update(paths: &AppPaths, slug: &str, f: impl FnOnce(&mut ProjectState)) -> Res<()> {
        let mut s = Self::load(paths);
        let p = s.projects.entry(slug.to_string()).or_default();
        f(p);
        p.updated_at = Some(util::now_iso());
        s.save(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_persists() {
        let d = tempfile::tempdir().unwrap();
        let paths = AppPaths::under(d.path());
        ProjectsState::update(&paths, "sluice", |p| {
            p.status = Status::Staged;
            p.run_command = Some("cargo run".into());
        })
        .unwrap();
        let s = ProjectsState::load(&paths);
        assert_eq!(s.get("sluice").status, Status::Staged);
        assert_eq!(s.get("sluice").run_command.as_deref(), Some("cargo run"));
    }
}

/// How many passing times of a job are kept.
pub const TIMES_KEPT: usize = 5;

/// The time to count down from: a little above the middle of the recent
/// ones (the second longest of five), so the countdown would rather finish
/// early than run out while the job is still going.
pub fn usual_time(times: &[u64]) -> Option<u64> {
    if times.is_empty() {
        return None;
    }
    let mut t = times.to_vec();
    t.sort_unstable();
    Some(t[(t.len() * 2 / 3).min(t.len() - 1)])
}

/// Each job's countdown time, from its recent history (or, for a project
/// checked before there was one, its last time).
pub fn usual_times(p: &ProjectState) -> BTreeMap<String, u64> {
    let mut out = p.check_secs.clone();
    for (job, times) in &p.check_history {
        if let Some(u) = usual_time(times) {
            out.insert(job.clone(), u);
        }
    }
    out
}

#[cfg(test)]
mod timing_tests {
    use super::*;

    #[test]
    fn one_quick_run_doesnt_shorten_the_countdown() {
        // Four runs near 5 minutes and a quick one (a small change).
        assert_eq!(usual_time(&[300, 310, 295, 320, 60]), Some(310));
        // Leaning long: of two, the longer; of three, the longest.
        assert_eq!(usual_time(&[100, 200]), Some(200));
        assert_eq!(usual_time(&[100, 150, 200]), Some(200));
        assert_eq!(usual_time(&[90]), Some(90));
        assert_eq!(usual_time(&[]), None);
    }

    #[test]
    fn history_wins_over_the_last_time() {
        let mut p = ProjectState::default();
        p.check_secs.insert("test".into(), 60);
        p.check_secs.insert("lint".into(), 20);
        p.check_history.insert("test".into(), vec![300, 310, 60]);
        let u = usual_times(&p);
        assert_eq!(u["test"], 310);
        assert_eq!(u["lint"], 20);
    }
}
