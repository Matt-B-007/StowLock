// SPDX-License-Identifier: GPL-3.0-or-later
//! How long the checks have left, from how long each job took the last time
//! they passed.

use super::Session;
use crate::proc;

/// Time left on a project's running checks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Eta {
    pub secs: u64,
    /// Running past last time's length.
    pub longer: bool,
}

/// None on a project's first check (nothing to go by), or with a job that
/// wasn't there last time.
pub(super) fn check_left(s: &Session) -> Option<Eta> {
    if s.usual.is_empty() || s.checks.is_some() {
        return None;
    }
    let (_, here, _) = s.jobs.as_ref()?;
    let jobs: Vec<&String> = here
        .iter()
        .filter(|j| s.rechecking.is_empty() || s.rechecking.contains(j))
        .collect();
    if jobs.is_empty() || jobs.iter().any(|j| !s.usual.contains_key(*j)) {
        return None;
    }
    let usual = |j: &String| s.usual.get(j).copied().unwrap_or(0);
    let Some((cur, el)) = proc::live_job_of(&s.slug) else {
        // Unpacking and setting up, before the first job's first step.
        return Some(Eta {
            secs: jobs.iter().map(|j| usual(j)).sum(),
            longer: false,
        });
    };
    let at = jobs.iter().position(|j| **j == cur)?;
    let u = usual(jobs[at]);
    let (now_left, longer) = if el < u {
        (u - el, false)
    } else {
        // Past last time's length: pytest's "[ 45%]" says how far along.
        let pct = proc::live_lines_of(&s.slug)
            .last()
            .and_then(|l| percent_of(l))
            .filter(|p| (5..100).contains(p));
        (pct.map(|p| el * (100 - p) / p).unwrap_or(0), true)
    };
    let after: u64 = jobs[at + 1..].iter().map(|j| usual(j)).sum();
    Some(Eta {
        secs: now_left + after,
        longer: longer && after == 0,
    })
}

/// The "[ 45%]" at the end of a pytest progress line.
pub(super) fn percent_of(line: &str) -> Option<u64> {
    let l = line.trim_end();
    let inner = l.strip_suffix("%]")?;
    let start = inner.rfind('[')?;
    inner[start + 1..].trim().parse().ok()
}

/// A long run of test progress marks ("........sF..") cut down so the line
/// fits in `max` characters, keeping the start and the end ("[ 45%]")
/// rather than ending in "…". The newest marks are kept.
pub(super) fn fit_progress(line: &str, max: usize) -> String {
    let chars: Vec<char> = line.chars().collect();
    if chars.len() <= max {
        return line.to_string();
    }
    let mark = |c: char| matches!(c, '.' | 's' | 'F' | 'E' | 'x' | 'X');
    // The longest run of marks.
    let (mut best, mut i) = ((0usize, 0usize), 0usize);
    while i < chars.len() {
        if mark(chars[i]) {
            let st = i;
            while i < chars.len() && mark(chars[i]) {
                i += 1;
            }
            if i - st > best.1 - best.0 {
                best = (st, i);
            }
        } else {
            i += 1;
        }
    }
    let run = best.1 - best.0;
    let over = chars.len() - max;
    if run < 8 || run <= over + 3 {
        return line.to_string();
    }
    let keep_from = best.0 + over;
    chars[..best.0]
        .iter()
        .chain(chars[keep_from..].iter())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pytest_percentages_are_read() {
        assert_eq!(percent_of("tests/test_x.py ....... [ 45%]"), Some(45));
        assert_eq!(percent_of("tests/test_x.py ....... [100%]"), Some(100));
        assert_eq!(percent_of("no percent here"), None);
    }

    #[test]
    fn long_progress_lines_keep_their_end() {
        let line = format!("tests/test_engine.py {} [ 45%]", ".".repeat(90));
        let f = fit_progress(&line, 60);
        assert_eq!(f.chars().count(), 60);
        assert!(f.starts_with("tests/test_engine.py ."), "{f}");
        assert!(f.ends_with(". [ 45%]"), "{f}");
        // The newest marks stay: a failure near the end is still there.
        let line = format!("t.py {}F [ 50%]", ".".repeat(80));
        assert!(fit_progress(&line, 40).contains("F [ 50%]"));
        // Short lines and lines without marks are left alone.
        assert_eq!(fit_progress("short", 60), "short");
        let words = "a long line of words ".repeat(5);
        assert_eq!(fit_progress(&words, 20), words);
    }
}
