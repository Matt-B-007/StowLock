// SPDX-License-Identifier: GPL-3.0-or-later
//! Ready to push: the Ready card and the release panel.
use super::*;

impl App {
    /// Push the project on screen: the pop-up shows it going through (or
    /// asks first, when something needs a tick: a public repo, an older
    /// version).
    pub(in crate::app) fn push_from_card(&mut self) {
        let id = self.slot_id;
        self.ready = vec![id];
        self.popup_rows(&[id]);
        if self.batch.rows.first().is_some_and(|r| r.will_push()) {
            self.start_push_all();
        }
    }

    /// Does something secret-looking stop the push?
    pub(in crate::app) fn secret_stops_push(&self) -> bool {
        self.push_blockers_now()
            .iter()
            .any(|b| pipeline::is_secret_blocker(b))
    }

    /// At the top of Stage once the checks pass: ready, and the push button
    /// right there (or what's in the way).
    pub(in crate::app) fn ready_card(&mut self, d: &mut Doc) {
        let Some(c) = self.session.checks.clone() else {
            return;
        };
        // Something secret-looking: which file, and what to do about it.
        if !c.secrets.is_empty() {
            self.secrets_block(d, &c);
            d.space(8.0);
        }
        let blockers = self.push_blockers_now();
        if !blockers.is_empty() {
            let others: Vec<&String> = blockers
                .iter()
                .filter(|b| !pipeline::is_secret_blocker(b))
                .collect();
            if !others.is_empty() {
                d.banner(doc::ERROR, |d| {
                    d.text(t("Can't push yet").heading().tone(doc::ERROR));
                    for b in others {
                        d.text(b.as_str());
                    }
                });
                d.space(8.0);
            }
            return;
        }
        let tag = self.session.tag.trim().to_string();
        let jobs = self
            .session
            .jobs
            .as_ref()
            .map(|(_, here, _)| here.len())
            .unwrap_or(0);
        let headline = ready_headline(
            &c.tests.summary,
            jobs,
            c.secrets.is_empty(),
            c.tests.duration.as_millis(),
        );
        let (mut push, mut review) = (false, false);
        d.card_active(true, |d| {
            d.row(|r| {
                r.picture("seal", 56, "Checks passed");
                r.text(t("Ready to push").display());
                r.fill();
            });
            // The headline; the full summary is in the Checks row.
            d.text(headline);
            d.space(6.0);
            d.row_wrap(|r| {
                let label = if tag.is_empty() {
                    "Push to GitHub".to_string()
                } else {
                    format!("Push {tag} to GitHub")
                };
                push |= r.add(B::primary(&label).icon(ui::icon::UPLOAD).glow(true));
                review |= r.button_icon(ui::icon::FILE_TEXT, "Review files first");
                r.text(muted("Ctrl+Enter pushes").small());
            });
        });
        // Ctrl+Enter here, unless a pop-up or Ctrl+K has it.
        if self.ready.is_empty()
            && self.palette.is_none()
            && self.key(crate::gui::keys::ENTER, true)
        {
            push = true;
        }
        if push {
            self.push_from_card();
        } else if review {
            self.open_review();
        }
        d.space(10.0);
    }

    /// The side panel: this release, what to do when a check fails, and the
    /// project's last pushes.
    pub(in crate::app) fn release_panel(&mut self, d: &mut Doc) {
        let s = self.session.clone();
        let failed = s
            .checks
            .as_ref()
            .is_some_and(|c| c.tests.status == TestStatus::Failed);
        if failed && s.outcome.is_none() {
            d.card(|d| {
                d.heading("Fixing it");
                for (i, line) in [
                    "Copy for AI, and paste it into the project's own chat.",
                    "Drop the fixed zip here (or anywhere on this window).",
                    "Re-check just the failed job: quicker while fixing.",
                    "One full check, then review and push.",
                ]
                .iter()
                .enumerate()
                {
                    d.text(format!("{}. {line}", i + 1));
                }
            });
        }
        // The release before this one (never this one's own tag).
        let prev = self
            .existing_tags()
            .into_iter()
            .chain(
                self.projects
                    .iter()
                    .find(|p| p.slug.eq_ignore_ascii_case(&s.slug))
                    .and_then(|p| p.last_tag.clone()),
            )
            .find(|t| t.trim() != s.tag.trim());
        // Only what the page doesn't already say (the version is at the top,
        // the secret scan in the checks).
        let changes = s.stage.as_ref().and_then(|st| st.changes.as_ref());
        if prev.is_some() || changes.is_some() {
            d.card(|d| {
                d.heading("Since the last version");
                let fact = |d: &mut Doc, k: &str, v: Txt| {
                    d.row(|r| {
                        r.text(muted(k).width(96));
                        r.text(v.elide());
                    });
                };
                if let Some(p) = &prev {
                    fact(d, "Last version", t(p).mono().small());
                }
                if let Some(ch) = changes {
                    fact(d, "Changes", t(ch.summary()));
                }
            });
        }
        let pushes: Vec<PushRecord> = self
            .history
            .pushes
            .iter()
            .rev()
            .filter(|r| r.slug.eq_ignore_ascii_case(&s.slug))
            .take(3)
            .cloned()
            .collect();
        if !pushes.is_empty() {
            d.card(|d| {
                d.heading("Last pushes");
                for r in &pushes {
                    d.row(|row| {
                        row.icon(ui::icon::CHECK, doc::SUCCESS);
                        row.text(t(r.tag.clone().unwrap_or_else(|| "(no tag)".into())).mono());
                        row.fill();
                        row.text(muted(r.when()).small());
                    });
                }
            });
        }
    }
}
