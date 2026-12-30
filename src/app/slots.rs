// SPDX-License-Identifier: GPL-3.0-or-later
//! Several projects at once. Each project being worked on is a slot: its
//! own session, the job running for it, its error and its GitHub build. The
//! selected slot lives in the App's own fields (so every screen works on it
//! as before); the others wait in `parked`. Work for a parked slot is done
//! by swapping it in for a moment.
use super::*;

/// One project in the active list.
pub(super) struct Slot {
    pub id: u64,
    pub session: Session,
    pub busy: Option<String>,
    pub cancel: Arc<AtomicBool>,
    pub error: Option<(Friendly, String)>,
    pub build: Option<BuildWatch>,
}

/// What a waiting project starts when its turn comes.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Queued {
    Stage,
    Recheck { jobs: Vec<String>, no_sandbox: bool },
}

/// Where a project in the list is, for the sidebar and Everything going on.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum SlotState {
    /// A zip loaded, nothing run yet (or no zip at all).
    Loaded,
    Waiting,
    Working {
        label: String,
        secs: u64,
        /// Time left on the checks, from last time.
        left: Option<super::eta::Eta>,
    },
    ChecksFailed,
    /// The tests passed, but something secret-looking stops the push.
    SecretFound,
    Stopped,
    Ready,
    /// Checks passed, but something stops the push (the tag already
    /// exists, a possible secret…): the reason.
    Blocked(String),
    Building {
        secs_left: Option<u64>,
        fraction: Option<f32>,
    },
    BuildFailed,
    /// Pushed (and built, or nothing to build).
    Done,
    Problem(String),
}

impl SlotState {
    /// Short words for the row ("Checking · 1:12").
    pub fn words(&self) -> String {
        match self {
            SlotState::Loaded => "Not checked yet".into(),
            SlotState::Waiting => "Waiting for its turn".into(),
            SlotState::Working {
                label,
                left: Some(e),
                ..
            } if e.secs > 0 => format!("{label} · {} left", after_push::clock(e.secs)),
            SlotState::Working {
                label,
                left: Some(e),
                ..
            } if e.longer => format!("{label} · longer than last time"),
            SlotState::Working { label, secs, .. } => {
                format!("{label} · {}", after_push::clock(*secs))
            }
            SlotState::ChecksFailed => "Checks failed".into(),
            SlotState::SecretFound => "Possible secret found".into(),
            SlotState::Stopped => "Checks stopped".into(),
            SlotState::Ready => "Ready to push".into(),
            SlotState::Blocked(why) => format!("Blocked: {why}"),
            SlotState::Building {
                secs_left: Some(0), ..
            } => "GitHub build · almost done".into(),
            SlotState::Building {
                secs_left: Some(s), ..
            } => format!("GitHub build · {} left", after_push::clock(*s)),
            SlotState::Building { .. } => "GitHub is building".into(),
            SlotState::BuildFailed => "GitHub build failed".into(),
            SlotState::Done => "Done".into(),
            SlotState::Problem(p) => p.clone(),
        }
    }

    /// Needs you (shown first in lists).
    pub fn needs_you(&self) -> bool {
        matches!(
            self,
            SlotState::ChecksFailed
                | SlotState::SecretFound
                | SlotState::BuildFailed
                | SlotState::Problem(_)
                | SlotState::Ready
                | SlotState::Blocked(_)
        )
    }

    /// The status light (ui/theme.slint's beads, or a tick): blue while
    /// something's running, green for ready, a tick for done.
    pub fn light(&self) -> doc::Tone {
        match self {
            SlotState::Loaded | SlotState::Waiting => "idle",
            SlotState::Working { .. } | SlotState::Building { .. } => "work",
            SlotState::Ready => "ok",
            SlotState::ChecksFailed
            | SlotState::SecretFound
            | SlotState::BuildFailed
            | SlotState::Problem(_) => doc::ERROR,
            SlotState::Stopped | SlotState::Blocked(_) => doc::WARNING,
            SlotState::Done => "done",
        }
    }

    /// The colour for its words.
    pub fn tone(&self) -> doc::Tone {
        match self {
            SlotState::Loaded | SlotState::Waiting => doc::MUTED,
            SlotState::Working { .. } | SlotState::Building { .. } => doc::INFO,
            SlotState::Ready => doc::ACCENT,
            SlotState::ChecksFailed
            | SlotState::SecretFound
            | SlotState::BuildFailed
            | SlotState::Problem(_) => doc::ERROR,
            SlotState::Stopped | SlotState::Blocked(_) => doc::WARNING,
            SlotState::Done => doc::SUCCESS,
        }
    }
}

/// One row of the active list.
#[derive(Debug, Clone)]
pub(super) struct SlotView {
    pub id: u64,
    pub slug: String,
    pub tag: String,
    pub state: SlotState,
    pub current: bool,
    /// When it finished (for leaving the list on its own).
    pub finished: bool,
}

/// Is this session about a project at all (a zip or a folder loaded)?
pub(super) fn has_project(s: &Session) -> bool {
    s.zip.is_some() || s.stage.is_some() || s.resumed
}

/// Opened from its folder to look at, with nothing done to it since.
pub(super) fn only_looked_at(s: &Session, busy: &Option<String>) -> bool {
    s.looking
        && busy.is_none()
        && s.queued.is_none()
        && s.zip.is_none()
        && s.checks.is_none()
        && s.outcome.is_none()
}

/// Something you're working on: it has a row in the list, and is kept when
/// another project comes on screen.
fn listed(s: &Session, busy: &Option<String>) -> bool {
    busy.is_some() || (has_project(s) && !only_looked_at(s, busy))
}

fn now_secs() -> i64 {
    chrono::Local::now().timestamp()
}

/// Where a project is, from its session, job, error and build.
/// A blocker, short enough for a row in the list ("The tag v1.0.0 already
/// exists." → "tag v1.0.0 already exists").
pub(super) fn short_reason(why: &str) -> String {
    let w = why.trim().trim_end_matches('.');
    let w = w.strip_prefix("The ").unwrap_or(w);
    let mut c = w.chars();
    let first = c
        .next()
        .map(|f| f.to_lowercase().collect::<String>())
        .unwrap_or_default();
    let s: String = first.chars().chain(c).collect();
    if s.chars().count() > 40 {
        let mut t: String = s.chars().take(39).collect();
        t.push('…');
        t
    } else {
        s
    }
}

pub(super) fn state_of(
    s: &Session,
    busy: &Option<String>,
    error: &Option<(Friendly, String)>,
    build: &Option<BuildWatch>,
) -> SlotState {
    if s.queued.is_some() {
        return SlotState::Waiting;
    }
    if let Some(b) = busy {
        let secs = s.busy_since.map(|t| t.elapsed().as_secs()).unwrap_or(0);
        return SlotState::Working {
            label: b.clone(),
            secs,
            left: super::eta::check_left(s),
        };
    }
    if let Some((f, _)) = error {
        return SlotState::Problem(
            f.message
                .split(['.', ':'])
                .next()
                .unwrap_or("Something went wrong")
                .chars()
                .take(48)
                .collect(),
        );
    }
    if let Some(o) = &s.outcome {
        // The release still has to be finished (or its tag removed): it
        // stays in the list, as something that needs you.
        let done = if o.release_failed.is_some() && o.tag.is_some() {
            SlotState::Problem("Release not finished".into())
        } else {
            SlotState::Done
        };
        if let Some(w) = build.as_ref().filter(|w| !w.dismissed) {
            return match &w.status {
                Some(crate::github::Build::Failed { .. }) => SlotState::BuildFailed,
                Some(crate::github::Build::Passed { .. })
                | Some(crate::github::Build::None)
                | Some(crate::github::Build::Cancelled { .. })
                | Some(crate::github::Build::Lost { .. }) => done,
                _ => {
                    let p = w.progress.as_ref();
                    SlotState::Building {
                        secs_left: p.and_then(|p| p.secs_left(now_secs())),
                        fraction: p.map(|p| p.fraction(now_secs())),
                    }
                }
            };
        }
        return done;
    }
    match &s.checks {
        Some(c) => match c.tests.status {
            TestStatus::Failed => SlotState::ChecksFailed,
            TestStatus::Cancelled => SlotState::Stopped,
            _ if c.partial => SlotState::Loaded,
            _ => SlotState::Ready,
        },
        None => SlotState::Loaded,
    }
}

impl App {
    /// The selected project, taken out of the App's fields.
    fn take_current(&mut self) -> Slot {
        let fresh = Session::new(&self.config);
        Slot {
            id: self.slot_id,
            session: std::mem::replace(&mut self.session, fresh),
            busy: self.busy.take(),
            cancel: std::mem::replace(&mut self.cancel, Arc::new(AtomicBool::new(false))),
            error: self.error.take(),
            build: self.build.take(),
        }
    }

    fn put_current(&mut self, s: Slot) {
        self.slot_id = s.id;
        self.session = s.session;
        self.busy = s.busy;
        self.cancel = s.cancel;
        self.error = s.error;
        self.build = s.build;
    }

    /// Show another project from the list on Stage.
    pub(super) fn select_slot(&mut self, id: u64) {
        if id == self.slot_id {
            self.tab = Tab::Stage;
            return;
        }
        let Some(i) = self.parked.iter().position(|s| s.id == id) else {
            return;
        };
        let s = self.parked.remove(i);
        let cur = self.take_current();
        // An empty Stage (no zip) isn't kept as a project of its own.
        if listed(&cur.session, &cur.busy) {
            self.parked.insert(i.min(self.parked.len()), cur);
        }
        self.put_current(s);
        self.tab = Tab::Stage;
        self.scroll_top = true;
    }

    /// Do something for a project whether or not it's the one on screen.
    /// None when it's no longer in the list.
    pub(super) fn with_slot<R>(&mut self, id: u64, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        if id == self.slot_id {
            return Some(f(self));
        }
        let i = self.parked.iter().position(|s| s.id == id)?;
        let s = self.parked.remove(i);
        let cur = self.take_current();
        let (tab, scroll) = (self.tab, self.scroll_top);
        self.put_current(s);
        self.in_background = true;
        let r = f(self);
        self.in_background = false;
        let back = self.take_current();
        self.put_current(cur);
        // Background work doesn't move you around.
        self.tab = tab;
        self.scroll_top = scroll;
        self.parked.insert(i.min(self.parked.len()), back);
        Some(r)
    }

    /// A new project for the list: shown on Stage straight away. The project
    /// on screen stays in the list (unless it was an empty Stage).
    pub(super) fn add_slot(&mut self, s: Session) {
        let cur = self.take_current();
        if listed(&cur.session, &cur.busy) {
            self.parked.push(cur);
        }
        self.next_slot += 1;
        let id = self.next_slot;
        self.put_current(Slot {
            id,
            session: s,
            busy: None,
            cancel: Arc::new(AtomicBool::new(false)),
            error: None,
            build: None,
        });
    }

    /// Put a newly loaded project where it belongs: into an empty Stage, or
    /// as a new row. A newer zip of a project already in the list asks first.
    pub(super) fn place_session(&mut self, s: Session) {
        let same = self
            .slot_views()
            .into_iter()
            .find(|v| !v.finished && v.slug.eq_ignore_ascii_case(&s.slug) && !s.slug.is_empty());
        if let Some(v) = same {
            // Only loaded, not staged yet: nothing to lose, so no question.
            let untouched = v.id == self.slot_id
                && self.busy.is_none()
                && self.session.stage.is_none()
                && self.session.outcome.is_none();
            if untouched {
                self.session = s;
                self.error = None;
                return;
            }
            self.replace_ask = Some((v.id, Box::new(s)));
            return;
        }
        if !listed(&self.session, &self.busy) {
            self.session = s;
            self.error = None;
            self.build = None;
        } else {
            self.add_slot(s);
        }
    }

    /// "Replace" in the newer-zip question: the older one's checks stop and
    /// the new zip takes its place.
    pub(super) fn replace_slot(&mut self, id: u64, s: Session) {
        self.with_slot(id, |a| {
            a.cancel.store(true, Ordering::Relaxed);
            a.session = s;
            a.error = None;
            a.build = None;
        });
        self.select_slot(id);
        self.tab = Tab::Stage;
    }

    /// Take a project off the list. Running work for it is stopped; a GitHub
    /// build keeps going on GitHub.
    pub(super) fn remove_slot(&mut self, id: u64) {
        self.ready.retain(|r| *r != id);
        if id == self.slot_id {
            // Its page goes with it.
            if self.tab == Tab::Stage {
                self.tab = Tab::Projects;
            }
            self.cancel.store(true, Ordering::Relaxed);
            let _ = self.take_current();
            match self.parked.pop() {
                Some(next) => self.put_current(next),
                None => {
                    self.next_slot += 1;
                    self.slot_id = self.next_slot;
                }
            }
        } else if let Some(i) = self.parked.iter().position(|s| s.id == id) {
            let s = self.parked.remove(i);
            s.cancel.store(true, Ordering::Relaxed);
        }
        self.save_watches();
    }

    /// How many projects are in the list (what `slot_views().len()` gives,
    /// without building the list).
    pub(super) fn slot_count(&self) -> usize {
        usize::from(listed(&self.session, &self.busy))
            + self
                .parked
                .iter()
                .filter(|s| listed(&s.session, &s.busy))
                .count()
    }

    pub(super) fn slot_views(&self) -> Vec<SlotView> {
        let mut v: Vec<SlotView> = Vec::new();
        let blockers = |s: &Session| self.blockers_for(s);
        let mut add = |id: u64,
                       s: &Session,
                       busy: &Option<String>,
                       err: &Option<(Friendly, String)>,
                       b: &Option<BuildWatch>,
                       current: bool| {
            if !listed(s, busy) {
                return;
            }
            let mut state = state_of(s, busy, err, b);
            // Passed, but not pushable: say why instead of "Ready".
            if state == SlotState::Ready {
                if let Some(why) = blockers(s).into_iter().next() {
                    state = if pipeline::is_secret_blocker(&why) {
                        SlotState::SecretFound
                    } else {
                        SlotState::Blocked(short_reason(&why))
                    };
                }
            }
            v.push(SlotView {
                id,
                slug: if s.slug.is_empty() {
                    "New project".into()
                } else {
                    s.slug.clone()
                },
                tag: s.tag.trim().to_string(),
                finished: state == SlotState::Done,
                state,
                current,
            });
        };
        add(
            self.slot_id,
            &self.session,
            &self.busy,
            &self.error,
            &self.build,
            true,
        );
        for s in &self.parked {
            add(s.id, &s.session, &s.busy, &s.error, &s.build, false);
        }
        // In the order they were added: a row stays where it is, whatever
        // its project is doing.
        v.sort_by_key(|x| x.id);
        v
    }

    /// How many checks are running now (unpacking counts: it's followed by
    /// the checks straight away).
    pub(super) fn heavy_running(&self) -> usize {
        let heavy = |s: &Session, b: &Option<String>| b.is_some() && s.heavy;
        usize::from(heavy(&self.session, &self.busy))
            + self
                .parked
                .iter()
                .filter(|s| heavy(&s.session, &s.busy))
                .count()
    }

    /// Is there room to check one more project now?
    pub(super) fn room_for_checks(&self) -> bool {
        let limit = match self.config.checks_at_once {
            0 => auto_checks_at_once(),
            n => n.clamp(1, 2) as usize,
        };
        self.heavy_running() < limit && !self.selftest_running
    }

    /// Any project being unpacked, checked, pushed or waiting its turn.
    pub(super) fn work_running(&self) -> Vec<String> {
        self.slot_views()
            .into_iter()
            .filter(|v| matches!(v.state, SlotState::Working { .. } | SlotState::Waiting))
            .map(|v| v.slug)
            .collect()
    }

    /// Put the selected project in line for checks.
    pub(super) fn queue_current(&mut self, q: Queued) {
        self.session.queued = Some(q);
        self.session.queued_at = Some(Instant::now());
        self.busy = Some("Waiting for its turn".into());
        self.log
            .for_project(&self.session.slug)
            .info("tests", "Waiting for another project's checks to finish");
    }

    /// Start whoever is next in line, while there's room.
    pub(super) fn pump_queue(&mut self) {
        loop {
            if !self.room_for_checks() {
                break;
            }
            let mut next: Option<(Instant, u64)> = None;
            let mut look = |id: u64, s: &Session| {
                if let (Some(_), Some(at)) = (&s.queued, s.queued_at) {
                    if next.is_none_or(|(t, _)| at < t) {
                        next = Some((at, id));
                    }
                }
            };
            look(self.slot_id, &self.session);
            for s in &self.parked {
                look(s.id, &s.session);
            }
            let Some((_, id)) = next else { break };
            self.with_slot(id, |a| {
                let q = a.session.queued.take();
                a.session.queued_at = None;
                a.busy = None;
                match q {
                    Some(Queued::Stage) => a.stage_now(),
                    Some(Queued::Recheck { jobs, no_sandbox }) => {
                        a.session.no_sandbox_once = no_sandbox;
                        a.recheck_jobs_now(jobs)
                    }
                    None => {}
                }
            });
        }
        // The self-test waits until no project is being checked.
        if self.selftest_waiting && self.heavy_running() == 0 {
            self.selftest_waiting = false;
            self.run_selftest();
        }
    }

    /// Leave the line (Cancel while waiting).
    pub(super) fn unqueue_current(&mut self) {
        if self.session.queued.take().is_some() {
            self.session.queued_at = None;
            self.busy = None;
        }
    }

    /// How long a finished project stays in the list.
    pub(super) const LEAVE_AFTER: Duration = Duration::from_secs(60);

    /// Seconds until a finished project leaves the list (None: it isn't
    /// finished, or you chose to keep it).
    pub(super) fn leaves_in(&self, id: u64) -> Option<u64> {
        if self.keep_done.contains(&id) {
            return None;
        }
        self.seen_done
            .get(&id)
            .map(|t| Self::LEAVE_AFTER.saturating_sub(t.elapsed()).as_secs())
    }

    /// Finished projects (pushed, and GitHub's build passed or there was none)
    /// leave the list about a minute after they finish, on screen or not,
    /// unless you chose to keep one. A failed build stays: it needs you.
    pub(super) fn tidy_slots(&mut self) {
        let views = self.slot_views();
        for v in &views {
            if v.finished {
                self.seen_done.entry(v.id).or_insert_with(Instant::now);
            }
        }
        // Forget ones no longer finished (re-staged) or gone.
        self.seen_done
            .retain(|id, _| views.iter().any(|v| v.id == *id && v.finished));
        let mut next: Option<Duration> = None;
        let mut stale = Vec::new();
        for v in views
            .iter()
            .filter(|v| v.finished && !self.keep_done.contains(&v.id))
        {
            let Some(t) = self.seen_done.get(&v.id) else {
                continue;
            };
            let left = Self::LEAVE_AFTER.saturating_sub(t.elapsed());
            if left.is_zero() {
                stale.push((v.id, v.slug.clone(), v.current));
            } else {
                next = Some(next.map_or(left, |n| n.min(left)));
            }
        }
        // Wake up when the next one is due (the window may be idle).
        if let Some(n) = next {
            self.repaint_after(n);
        }
        for (id, slug, current) in stale {
            self.remove_slot(id);
            if current {
                self.toast(&format!(
                    "{slug} is done and has left the list. It's in All releases."
                ));
            }
        }
    }

    /// Move to the next or previous project in the list (Alt+Down / Alt+Up).
    pub(super) fn cycle_slot(&mut self, forward: bool) {
        let ids: Vec<u64> = self.slot_views().iter().map(|v| v.id).collect();
        if ids.len() < 2 {
            return;
        }
        let i = ids.iter().position(|i| *i == self.slot_id).unwrap_or(0);
        let next = if forward {
            (i + 1) % ids.len()
        } else {
            (i + ids.len() - 1) % ids.len()
        };
        self.select_slot(ids[next]);
    }

    /// Read a project's session and job without switching to it (tests).
    #[cfg(test)]
    pub(super) fn with_slot_ref<R>(
        &self,
        id: u64,
        f: impl FnOnce(&Session, &Option<String>) -> R,
    ) -> R {
        if id == self.slot_id {
            return f(&self.session, &self.busy);
        }
        let s = self
            .parked
            .iter()
            .find(|s| s.id == id)
            .expect("no such project");
        f(&s.session, &s.busy)
    }

    /// Mark a project as being checked, or done (tests: no real check needed).
    #[cfg(test)]
    pub(super) fn pretend_checking(&mut self, id: u64, on: bool) {
        self.with_slot(id, |a| {
            a.busy = on.then(|| "Checking".to_string());
            a.session.heavy = on;
            a.session.busy_since = on.then(Instant::now);
        });
        if !on {
            self.pump_queue();
        }
    }

    // ------------------------------------------------- builds after restart

    /// GitHub builds being followed, saved so their countdowns come back if
    /// StowLock is closed while GitHub is still building.
    pub(super) fn save_watches(&self) {
        let mut list: Vec<SavedWatch> = Vec::new();
        let mut add = |b: &Option<BuildWatch>| {
            if let Some(w) = b
                .as_ref()
                .filter(|w| !w.dismissed && w.status.as_ref().is_none_or(|b| b.worth_following()))
            {
                list.push(SavedWatch {
                    owner: w.owner.clone(),
                    slug: w.slug.clone(),
                    tag: w.tag.clone(),
                    commit: w.commit.clone(),
                    local_passed: w.local_passed,
                    saved_at: now_secs(),
                });
            }
        };
        add(&self.build);
        for s in &self.parked {
            add(&s.build);
        }
        let _ = util::write_json(&self.paths.state_dir.join("builds.json"), &list);
    }

    /// At start-up: follow the builds that were running when StowLock closed
    /// (within the last 2 hours), each as a row in the list.
    pub(super) fn resume_watches(&mut self) {
        let list: Vec<SavedWatch> =
            util::read_json_or_default(&self.paths.state_dir.join("builds.json"));
        for w in list {
            if now_secs() - w.saved_at > 2 * 3600 {
                continue;
            }
            let mut s = Session::new(&self.config);
            s.slug = w.slug.clone();
            s.owner = w.owner.clone();
            s.tag = w.tag.clone().unwrap_or_default();
            s.resumed = true;
            s.outcome = Some(PushOutcome {
                url: format!("https://github.com/{}/{}", w.owner, w.slug),
                tag: w.tag.clone(),
                commit: Some(w.commit.clone()),
                ..Default::default()
            });
            self.add_slot(s);
            self.watch_build_for(w.owner, w.slug, w.commit, w.tag, w.local_passed);
        }
        // Start on an empty Stage, as usual; the builds wait in the list.
        if !self.parked.is_empty() || has_project(&self.session) {
            let cur = self.take_current();
            if has_project(&cur.session) {
                self.parked.push(cur);
            }
            self.next_slot += 1;
            self.slot_id = self.next_slot;
        }
    }
}

/// A build being followed, as saved in builds.json.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub(super) struct SavedWatch {
    pub owner: String,
    pub slug: String,
    pub tag: Option<String>,
    pub commit: String,
    pub local_passed: bool,
    pub saved_at: i64,
}

/// "Automatic": how many projects to check at once on this computer. A
/// check (a Rust build, say) keeps about four cores busy and can take 3 GB
/// of memory, so: one per four cores and per 3 GB free, at least 1, at most 4.
pub(super) fn auto_checks_at_once() -> usize {
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    let free_gb = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|m| mem_available_kb(&m))
        .map_or(4, |kb| (kb / 1024 / 1024) as usize);
    checks_for(cores, free_gb)
}

fn checks_for(cores: usize, free_gb: usize) -> usize {
    (cores / 4).min(free_gb / 3).clamp(1, 4)
}

fn mem_available_kb(meminfo: &str) -> Option<u64> {
    meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))
        .and_then(|v| v.split_whitespace().next()?.parse().ok())
}

#[cfg(test)]
mod auto_tests {
    use super::*;

    #[test]
    fn automatic_follows_cores_and_memory() {
        assert_eq!(checks_for(2, 8), 1, "a small laptop: one");
        assert_eq!(checks_for(8, 16), 2);
        assert_eq!(checks_for(16, 64), 4);
        assert_eq!(checks_for(32, 128), 4, "never more than four");
        assert_eq!(checks_for(16, 5), 1, "short of memory: one");
        assert_eq!(
            mem_available_kb("MemTotal: 32000000 kB\nMemAvailable:   12582912 kB\n"),
            Some(12_582_912)
        );
        assert!((1..=4).contains(&auto_checks_at_once()));
    }
}
