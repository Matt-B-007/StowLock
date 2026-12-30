// SPDX-License-Identifier: GPL-3.0-or-later
//! Each project's last tries (`tries.json`): when it was checked, here or on
//! GitHub, and how many problems there were, so you can see them go down.
//! A file of its own: older versions of StowLock don't read or change it.

use crate::config::AppPaths;
use crate::util::{self, Res};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How many tries are kept for each project.
pub const KEPT: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Try {
    pub at: String,
    pub tag: Option<String>,
    /// GitHub's build (its address) rather than the checks here.
    pub build: Option<String>,
    /// 0 = passed.
    pub problems: usize,
    /// What was wrong, in a few words, when that's clear.
    pub why: Option<String>,
    /// Only these jobs were checked.
    pub partial: bool,
}

impl Try {
    pub fn when(&self) -> String {
        match chrono::DateTime::parse_from_rfc3339(&self.at) {
            Ok(t) => crate::clock::when(&t.with_timezone(&chrono::Local)),
            Err(_) => self.at.clone(),
        }
    }
    pub fn result(&self) -> String {
        match self.problems {
            0 => "Passed".into(),
            n => util::count(n, "problem"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Tries {
    /// By project name in small letters, oldest first.
    pub projects: BTreeMap<String, Vec<Try>>,
}

fn file(paths: &AppPaths) -> std::path::PathBuf {
    paths.state_dir.join("tries.json")
}

impl Tries {
    pub fn load(paths: &AppPaths) -> Self {
        util::read_json_or_default(&file(paths))
    }

    fn save(&self, paths: &AppPaths) -> Res<()> {
        util::ensure_private_dir(&paths.state_dir)?;
        util::write_json(&file(paths), self)
    }

    /// Oldest first.
    pub fn of(&self, slug: &str) -> &[Try] {
        self.projects
            .get(&slug.to_lowercase())
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Add a try and save. The same GitHub build followed again (re-run, or
    /// after a restart) updates its line instead of adding one.
    pub fn add(&mut self, paths: &AppPaths, slug: &str, t: Try) -> Res<()> {
        let list = self.projects.entry(slug.to_lowercase()).or_default();
        if t.build.is_some() {
            list.retain(|x| x.build != t.build);
        }
        list.push(t);
        let extra = list.len().saturating_sub(KEPT);
        list.drain(..extra);
        self.save(paths)
    }

    pub fn clear(&mut self, paths: &AppPaths) -> Res<()> {
        self.projects.clear();
        self.save(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_twenty_across_restarts() {
        let d = tempfile::tempdir().unwrap();
        let paths = AppPaths::under(d.path());
        let mut t = Tries::load(&paths);
        for n in 0..25 {
            let one = Try {
                problems: n,
                ..Default::default()
            };
            t.add(&paths, "Sluice", one).unwrap();
        }
        let t = Tries::load(&paths);
        let got: Vec<usize> = t.of("sluice").iter().map(|x| x.problems).collect();
        assert_eq!(got, (5..25).collect::<Vec<_>>());
        assert!(t.of("other").is_empty());
    }

    #[test]
    fn a_build_followed_again_is_one_try() {
        let d = tempfile::tempdir().unwrap();
        let paths = AppPaths::under(d.path());
        let mut t = Tries::default();
        for problems in [2, 0] {
            let one = Try {
                build: Some("https://github.com/o/r/actions/runs/1".into()),
                problems,
                ..Default::default()
            };
            t.add(&paths, "app", one).unwrap();
        }
        assert_eq!(t.of("app").len(), 1);
        assert_eq!(t.of("app")[0].result(), "Passed");
        t.clear(&paths).unwrap();
        assert!(Tries::load(&paths).of("app").is_empty());
    }
}
