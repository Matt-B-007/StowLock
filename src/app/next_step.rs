// SPDX-License-Identifier: GPL-3.0-or-later
//! The bottom bar's main button: the one next thing to do with the project on
//! screen. It's always at the bottom right, whatever the page above shows, and
//! the page itself has no other main button.
use super::*;

/// The next thing to do with a staged project.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Next {
    /// Run the checks (again): what the button says.
    Check(&'static str),
    CheckWithoutSandbox,
    /// StowLock's time limit stopped them: check with this many seconds.
    MoreTime(u64),
    CopyForAi,
    LoadFixed,
    SignIn,
    Push,
    /// Past a check that didn't pass, so by way of the review.
    ReviewPush,
    // After a push:
    FinishRelease,
    CopyBuildPrompt,
    RerunBuild,
    AddZip,
}

impl Next {
    fn icon(&self) -> &'static str {
        match self {
            Next::Check(_) | Next::CheckWithoutSandbox | Next::MoreTime(_) | Next::RerunBuild => {
                ui::icon::REFRESH
            }
            Next::CopyForAi | Next::CopyBuildPrompt => ui::icon::COPY,
            Next::LoadFixed | Next::Push | Next::ReviewPush => ui::icon::UPLOAD,
            Next::SignIn | Next::FinishRelease | Next::AddZip => "",
        }
    }
}

/// How long Push waits after the checks finish. The page changes at that
/// moment: a click meant for something else mustn't push.
const ARM: Duration = Duration::from_millis(1000);

impl App {
    /// A release that's on GitHub as a tag only.
    pub(super) fn release_unfinished(&self) -> bool {
        self.session
            .outcome
            .as_ref()
            .is_some_and(|o| o.release_failed.is_some() && o.tag.is_some())
    }

    /// GitHub's build failed, and its card is still open.
    fn build_needs_you(&self) -> Option<&BuildWatch> {
        self.build
            .as_ref()
            .filter(|w| !w.dismissed && self.build_failed())
    }

    pub(super) fn next_step(&self) -> Next {
        let s = &self.session;
        if s.outcome.is_some() || s.resumed {
            if self.release_unfinished() {
                return Next::FinishRelease;
            }
            return match self.build_needs_you().and_then(|w| w.status.as_ref()) {
                Some(crate::github::Build::Failed { log, .. }) => {
                    if crate::github::looks_transient(log) {
                        Next::RerunBuild
                    } else {
                        Next::CopyBuildPrompt
                    }
                }
                _ => Next::AddZip,
            };
        }
        let Some(c) = &s.checks else {
            return Next::Check("Run the checks");
        };
        let blockers = self.push_blockers_now();
        if blockers.is_empty() {
            return if self.checks_passed() {
                Next::Push
            } else {
                Next::ReviewPush
            };
        }
        let why = &c.tests.summary;
        match c.tests.status {
            _ if s.override_tests => {}
            TestStatus::Failed if self.config.run_tests_before_push => {
                return if why.contains(crate::preflight::SANDBOX_BLOCKED) {
                    Next::CheckWithoutSandbox
                } else if why.contains(crate::preflight::TIME_LIMIT) {
                    Next::MoreTime((self.config.test_timeout_secs * 2).min(6 * 3600))
                } else {
                    Next::CopyForAi
                };
            }
            TestStatus::Cancelled => return Next::Check("Re-check"),
            _ if c.partial => return Next::Check("Run the full check"),
            _ => {}
        }
        if self.secret_stops_push() {
            Next::LoadFixed
        } else if self.env.checked && !self.env.ready() {
            Next::SignIn
        } else {
            // Something about the version, say: the bar gives the reason.
            Next::Push
        }
    }

    /// "Push v0.2.0 to GitHub", or shorter in a small window.
    pub(super) fn push_label(&self, width: f32) -> String {
        let tag = self.session.tag.trim();
        match (tag.is_empty(), width >= 640.0) {
            (true, _) => "Push to GitHub".into(),
            (false, true) => format!("Push {tag} to GitHub"),
            (false, false) => format!("Push {tag}"),
        }
    }

    fn next_label(&self, next: &Next, width: f32) -> String {
        match next {
            Next::Check(what) => what.to_string(),
            Next::CheckWithoutSandbox => "Re-check without the sandbox".into(),
            Next::MoreTime(secs) => format!(
                "Allow {} and re-check",
                crate::clock::took(u128::from(*secs) * 1000)
            ),
            Next::CopyForAi => "Copy for AI".into(),
            Next::LoadFixed => "Load a fixed zip…".into(),
            Next::SignIn => "Sign in to GitHub…".into(),
            Next::Push => self.push_label(width),
            Next::ReviewPush => "Review & push…".into(),
            Next::FinishRelease => "Finish the release".into(),
            Next::CopyBuildPrompt => "Copy fix prompt for AI".into(),
            Next::RerunBuild => "Re-run on GitHub".into(),
            Next::AddZip => "Add another zip…".into(),
        }
    }

    /// Has Push been there long enough to be clicked on purpose?
    fn push_armed(&mut self) -> bool {
        let Some(t) = self.session.checked_at else {
            return true;
        };
        let left = ARM.saturating_sub(t.elapsed());
        if !left.is_zero() {
            self.repaint_after(left);
        }
        left.is_zero()
    }

    /// The bar for a staged project (or a push that's being followed): where
    /// it stands, one or two other things to do, and the main button.
    pub(super) fn next_bar(&mut self, d: &mut Doc) {
        let s = self.session.clone();
        let next = self.next_step();
        let label = self.next_label(&next, d.width());
        let blockers = if s.outcome.is_some() || s.resumed {
            Vec::new()
        } else {
            self.push_blockers_now()
        };
        let enabled = match next {
            Next::Push => blockers.is_empty() && self.push_armed(),
            _ => true,
        };
        let (mut go, mut view, mut review) = (false, false, false);
        let wide = d.width() >= 640.0;
        d.row(|r| {
            let bad = |r: &mut doc::Row, what: &str| {
                r.icon(ui::icon::CIRCLE_X, doc::ERROR);
                r.text(t(what).tone(doc::ERROR).elide().tip(what));
            };
            if s.outcome.is_some() || s.resumed {
                let nothing = s.outcome.as_ref().is_some_and(|o| o.nothing_to_push);
                match &next {
                    Next::FinishRelease => bad(r, "Pushed, but the release isn't finished"),
                    _ if self.build_failed() => bad(r, "Pushed, but GitHub's build failed"),
                    _ if s.resumed => {
                        r.muted("Following GitHub's build of an earlier push.");
                    }
                    _ if nothing => {
                        r.muted("No changes to push.");
                    }
                    _ => {
                        let tag = s.outcome.as_ref().and_then(|o| o.tag.clone());
                        let tag = tag.map(|t| format!(" · {t}")).unwrap_or_default();
                        r.icon(ui::icon::CIRCLE_CHECK, doc::SUCCESS);
                        r.text(
                            t(format!("Pushed to github.com/{}/{}{tag}", s.owner, s.slug))
                                .strong()
                                .elide(),
                        );
                    }
                }
                // (In a small window, what went wrong needs the room.)
                if wide || next == Next::AddZip {
                    view = r.button_icon(ui::icon::EXTERNAL, "View on GitHub");
                }
            } else if s.checks.is_none() {
                r.text(muted("The checks haven't run. Nothing goes to GitHub yet.").elide());
            } else if let Some(b) = blockers.first() {
                let more = match blockers.len() - 1 {
                    0 => String::new(),
                    n => format!(" (and {n} more)"),
                };
                bad(r, &format!("Blocked: {b}{more}"));
            } else {
                r.text(
                    muted(if wide {
                        "Nothing goes to GitHub until you push. Ctrl+Enter pushes."
                    } else {
                        "Ctrl+Enter pushes"
                    })
                    .elide(),
                );
                if next == Next::Push {
                    review = r.button_icon(ui::icon::FILE_TEXT, "Review files first");
                }
            }
            go = r.add(
                B::primary(&label)
                    .icon(next.icon())
                    .enabled(enabled)
                    .glow(true),
            );
        });
        // Ctrl+Enter, unless a pop-up or Ctrl+K has it.
        if next == Next::Push
            && enabled
            && self.ready.is_empty()
            && self.palette.is_none()
            && self.key(crate::gui::keys::ENTER, true)
        {
            go = true;
        }
        if view {
            let _ = proc::xdg_open(&format!("https://github.com/{}/{}", s.owner, s.slug));
        }
        if review {
            self.open_review();
        }
        if go {
            self.do_next(next);
        }
    }

    fn do_next(&mut self, next: Next) {
        match next {
            Next::Check(_) => self.recheck(),
            Next::CheckWithoutSandbox => self.recheck_without_sandbox(),
            Next::MoreTime(secs) => {
                self.config.test_timeout_secs = secs;
                self.save_config();
                self.recheck();
            }
            Next::CopyForAi => self.copy_checks_for_ai(),
            Next::LoadFixed | Next::AddZip => self.pick_zip(),
            Next::SignIn => self.open_account_settings(),
            Next::Push => self.push_from_card(),
            Next::ReviewPush => self.open_review(),
            Next::FinishRelease => {
                let s = &self.session;
                let tag = s.outcome.as_ref().and_then(|o| o.tag.clone());
                let beta = s.channel == Channel::Beta;
                let (owner, slug) = (s.owner.clone(), s.slug.clone());
                if let Some(tag) = tag {
                    self.fix_release(true, owner, slug, tag, beta);
                }
            }
            Next::CopyBuildPrompt | Next::RerunBuild => {
                let status = self.build.as_ref().and_then(|w| w.status.clone());
                if let Some(crate::github::Build::Failed { url, step, log }) = status {
                    if next == Next::RerunBuild {
                        self.rerun_build(url);
                    } else {
                        self.copy_build_prompt(&step, &log);
                    }
                }
            }
        }
    }

    /// Settings, at the GitHub account.
    pub(super) fn open_account_settings(&mut self) {
        self.tab = Tab::Settings;
        self.settings_jump = Some("GitHub account");
        self.settings_picked = Some("GitHub account");
    }
}
