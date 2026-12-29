// SPDX-License-Identifier: GPL-3.0-or-later
//! The App's action bar code (part of the StowLock window).
use super::*;

impl App {
    pub(super) fn log_drawer(&mut self, d: &mut Doc) {
        d.space(8.0);
        if d.fold("Log", "", self.show_log) {
            self.show_log = !self.show_log;
        }
        if !self.show_log {
            return;
        }
        // With several projects, this project's lines (and StowLock's own).
        let several = self.slot_count() > 1;
        let slug = self.session.slug.clone();
        let mut copy = false;
        let all = &mut self.log_all;
        d.row(|r| {
            copy = r.small("Copy log");
            if several {
                r.switch(all, "Every project's lines");
            }
            r.fill();
        });
        if copy {
            self.copy(&report::redact(&self.log.text(), &self.redact_ctx()));
            self.toast("Log copied (personal details removed).");
        }
        let only = (several && !self.log_all).then_some(slug);
        // The lines are made again only when the log or the filter changes.
        let key = (self.log.version(), only.clone());
        if self.log_view.as_ref().is_none_or(|(k, _)| *k != key) {
            let lines = self
                .log
                .recent(400, |e| {
                    only.as_ref()
                        .is_none_or(|s| e.project.is_empty() || e.project == *s)
                })
                .into_iter()
                .map(|e| {
                    let line = if e.project.is_empty() || only.is_some() {
                        e.line()
                    } else {
                        format!("{} ({})", e.line(), e.project)
                    };
                    (e.level, line)
                })
                .collect();
            self.log_view = Some((key, lines));
        }
        let all: Vec<&String> = self
            .log_view
            .iter()
            .flat_map(|(_, l)| l)
            .map(|(_, line)| line)
            .collect();
        let text: Vec<String> = all[all.len().saturating_sub(150)..]
            .iter()
            .map(|s| s.to_string())
            .collect();
        d.code_tail(&text.join("\n"), "Log");
    }

    pub(super) fn action_bar(&mut self, d: &mut Doc) {
        let s = self.session.clone();
        let busy = self.busy.clone();
        if s.resumed {
            d.text(muted("Following GitHub's build of an earlier push."));
            return;
        }
        if s.zip.is_none() && s.stage.is_none() {
            let n = self.slot_count();
            d.text(muted(if n > 0 {
                format!(
                    "{} in the list. Add another zip, or pick one in the sidebar.",
                    util::count(n, "project")
                )
            } else {
                "No project loaded.".to_string()
            }));
            return;
        }
        let name_ok = detect::name_problem(&s.slug).is_none();
        if s.archive_only {
            let mut go = false;
            d.row(|r| {
                r.text(muted(format!(
                    "Will file the zip under _archive/{}/. Nothing will be pushed.",
                    s.slug
                )));
                let ok = busy.is_none() && name_ok && s.zip.is_some();
                go = r.add(B::primary("Archive the zip").enabled(ok).glow(true));
            });
            if go {
                self.archive_note_seen = true;
                self.archive_only();
            }
            return;
        }
        let Some(_) = s.stage.as_ref() else {
            // Why the button can't be pressed, said beside it.
            let why = self.stage_blocker();
            if let Some(b) = &busy {
                self.busy_line(d, b);
                return;
            }
            let mut go = false;
            d.row(|r| {
                if let Some(why) = &why {
                    r.icon(ui::icon::CIRCLE_X, doc::ERROR);
                    r.text(t(why).tone(doc::ERROR));
                } else {
                    r.text(muted(if s.auto_stage.is_some() {
                        "Starting the checks… Nothing goes to GitHub yet."
                    } else {
                        "Unpack and check the project. Nothing goes to GitHub yet."
                    }));
                }
                go = r.add(
                    B::primary("Stage & check")
                        .enabled(why.is_none())
                        .glow(true),
                );
            });
            if go {
                self.stage();
            }
            return;
        };
        let blockers = self.push_blockers_now();
        let pushed = s
            .outcome
            .as_ref()
            .map(|o| !o.nothing_to_push)
            .unwrap_or(false);
        // When the checks you started pass, go straight to the review.
        if s.review_when_ready && busy.is_none() && s.checks.is_some() {
            self.session.review_when_ready = false;
            if blockers.is_empty() && s.outcome.is_none() {
                self.open_review();
            }
        }
        if self.session.confirm {
            self.review_bar(d);
            return;
        }
        if let Some(b) = &busy {
            self.busy_line(d, b);
            return;
        }
        let passed = self.checks_passed();
        // Pushed, with something still to do about it.
        let trouble = if self.build_failed() {
            Some("Pushed, but GitHub's build failed")
        } else if s
            .outcome
            .as_ref()
            .is_some_and(|o| o.release_failed.is_some() && o.tag.is_some())
        {
            Some("Pushed, but the release isn't finished")
        } else {
            None
        };
        let (mut add, mut view, mut review) = (false, false, false);
        let mut more: Vec<String> = Vec::new();
        d.row(|r| {
            if let (true, Some(what)) = (pushed, trouble) {
                r.icon(ui::icon::CIRCLE_X, doc::ERROR);
                r.text(t(what).tone(doc::ERROR).elide());
            } else if pushed {
                r.icon(ui::icon::CIRCLE_CHECK, doc::SUCCESS);
                r.text(
                    t(format!(
                        "Pushed to github.com/{}/{}{}",
                        s.owner,
                        s.slug,
                        s.outcome
                            .as_ref()
                            .and_then(|o| o.tag.clone())
                            .map(|t| format!(" · {t}"))
                            .unwrap_or_default()
                    ))
                    .strong()
                    .elide(),
                );
            } else if s.checks.is_none() {
                r.muted(
                    "The checks haven't run: Re-check tests the project before anything is pushed.",
                );
            } else if let Some(b) = blockers.first() {
                r.icon(ui::icon::CIRCLE_X, doc::ERROR);
                r.text(t(format!("Blocked: {b}")).tone(doc::ERROR));
                more = blockers.iter().skip(1).take(2).cloned().collect();
            } else {
                // The Ready card on the page says it's ready, and where to.
                r.muted("Nothing goes to GitHub until you push.");
            }
            if pushed {
                view = r.button_icon(ui::icon::EXTERNAL, "View on GitHub");
                // The way on, unless a failed build comes first.
                add = if trouble.is_some() {
                    r.button("Add another zip…")
                } else {
                    r.add(B::primary("Add another zip…").glow(true))
                };
                return;
            }
            // Passed: the Ready card on the page has the push button (one
            // place to push from). This one stays for pushing past a check,
            // which goes through the review.
            if passed || s.checks.is_none() {
                return;
            }
            r.fill();
            review = r.add(
                B::primary("Review & push…")
                    .icon(ui::icon::UPLOAD)
                    .enabled(blockers.is_empty())
                    .glow(true),
            );
        });
        for m in &more {
            d.text(muted(format!("Also: {m}")).small());
        }
        if add {
            self.pick_zip();
        }
        if view {
            let url = format!("https://github.com/{}/{}", s.owner, s.slug);
            let _ = proc::xdg_open(&url);
        }
        if review {
            self.open_review();
        }
    }

    /// What's running for this project, how long it's taken, and Cancel
    /// (named after the project when there are several).
    fn busy_line(&mut self, d: &mut Doc, busy: &str) {
        let several = self.slot_count() > 1;
        let slug = self.session.slug.clone();
        let secs = self
            .session
            .busy_since
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0);
        let text = if self.session.queued.is_some() {
            let ahead = self
                .work_running()
                .into_iter()
                .filter(|w| *w != slug)
                .collect::<Vec<_>>();
            if ahead.is_empty() {
                "Waiting for its turn".to_string()
            } else {
                format!("Waiting: starts after {}", ahead.join(", "))
            }
        } else {
            let who = if several {
                format!("{busy} {slug}")
            } else {
                busy.to_string()
            };
            // A countdown from last time's checks; counting up on a project's
            // first check, or once past last time's length.
            match super::eta::check_left(&self.session) {
                Some(e) if e.secs > 0 => {
                    format!("{who} · about {} left", after_push::clock(e.secs))
                }
                Some(e) if e.longer => format!(
                    "{who} · taking longer than last time · {} so far",
                    after_push::clock(secs)
                ),
                Some(_) => format!("{who} · finishing up"),
                None => format!("{who} · {} total", after_push::clock(secs)),
            }
        };
        let cancel = if self.session.queued.is_some() {
            "Leave the line".to_string()
        } else if several {
            format!("Cancel {slug}")
        } else {
            "Cancel".to_string()
        };
        let mut go = false;
        d.row(|r| {
            // A steady light: the card doing the work has the moving parts.
            r.orb("work");
            r.text(t(text).elide());
            go = r.button(&cancel);
        });
        if go {
            self.cancel_current();
        }
    }

    /// Is the version older than a release, and is this a new public repo?
    pub(super) fn review_facts(&self) -> (Option<String>, bool) {
        let s = &self.session;
        let older =
            version::newer_existing(s.tag.trim(), &self.config.tag_prefix, &self.existing_tags());
        (older, s.mode == Mode::New && !s.private)
    }

    /// The bottom bar while reviewing: Back, and a button that says exactly
    /// what it will do.
    fn review_bar(&mut self, d: &mut Doc) {
        let s = self.session.clone();
        // The same blockers as the bottom bar: the review page can't push
        // past them (a ready pop-up used to lead here and push anyway).
        let blockers = self.push_blockers_now();
        let tag = s.tag.trim().to_string();
        let armed = s
            .confirm_at
            .map(|t| t.elapsed().as_secs_f32() >= 0.5)
            .unwrap_or(true);
        if let (false, Some(t)) = (armed, s.confirm_at) {
            // One redraw when the button becomes clickable.
            self.repaint_after(Duration::from_millis(500).saturating_sub(t.elapsed()));
        }
        let (older, public_new) = self.review_facts();
        let blocked = blockers.first().map(|b| format!("Blocked: {b}"));
        let waiting = if let Some(b) = blocked.as_deref() {
            Some(b)
        } else if public_new && !s.public_ack {
            Some("Tick the box above to confirm the repo will be public.")
        } else if older.is_some() && !s.older_ack {
            Some("Tick the box above to push this older version.")
        } else {
            None
        };
        // A long name would push the button off the window.
        let to = if s.slug.chars().count() <= 24 {
            s.slug.clone()
        } else {
            "GitHub".to_string()
        };
        let label = if tag.is_empty() {
            format!("Push to {to}")
        } else {
            format!("Push {tag} to {to}")
        };
        let ready = armed && waiting.is_none() && self.busy.is_none();
        let (mut close, mut go) = (false, false);
        d.row(|r| {
            match waiting {
                Some(w) => r.text(t(w).tone(doc::WARNING)),
                None => r.muted("Ctrl+Enter pushes · Esc goes back"),
            }
            close = r.button("Back");
            go = r.add(
                B::primary(&label)
                    .icon(ui::icon::UPLOAD)
                    .enabled(ready)
                    .glow(true),
            );
        });
        if ready && self.key(crate::gui::keys::ENTER, true) {
            go = true;
        }
        if self.palette.is_none()
            && !self.show_shortcuts
            && self.key(crate::gui::keys::ESCAPE, false)
        {
            close = true;
        }
        if close {
            self.session.confirm = false;
        }
        if go {
            self.session.confirm = false;
            self.push();
        }
    }

    /// The review page: everything about the push in one place, with the
    /// files that changed and the release notes.
    pub(super) fn review_page(&mut self, d: &mut Doc) {
        if self.session.workflow_publishes.is_none() {
            if let Some(st) = &self.session.stage {
                self.session.workflow_publishes =
                    Some(crate::workflows::publishes_releases(&st.dir));
            }
        }
        let s = self.session.clone();
        let Some(stage) = s.stage.clone() else {
            self.session.confirm = false;
            return;
        };
        let tag = s.tag.trim().to_string();
        if self
            .session
            .review_notes
            .as_ref()
            .is_none_or(|(t, _)| *t != tag)
        {
            let notes = if tag.is_empty() {
                None
            } else {
                version::changelog_notes(&stage.dir, &tag)
            };
            self.session.review_notes = Some((tag.clone(), notes));
            self.session.review_files = if stage.changes.is_none() {
                git::files_to_commit(&stage.dir)
                    .iter()
                    .map(|f| f.display().to_string())
                    .collect()
            } else {
                Vec::new()
            };
        }
        let first_files = self.session.review_files.clone();
        let notes = self.session.review_notes.clone().and_then(|(_, n)| n);
        let (older_tag, public_new) = self.review_facts();
        d.space(8.0);
        // A job GitHub runs in a container: the moment to run it here too.
        if self.busy.is_none() {
            if let Some(c) = s.checks.clone() {
                self.container_offer(d, &c, true);
            }
        }
        let tests = s
            .checks
            .as_ref()
            .map(|c| c.tests.summary.clone())
            .unwrap_or_default();
        let sess = &mut self.session;
        d.card_active(true, |d| {
            d.row(|r| {
                r.icon(ui::icon::UPLOAD, doc::ACCENT);
                r.text(t("Review the push").heading());
                r.text(muted("Check the details, then push.").small());
                r.fill();
            });
            d.space(8.0);
            let fact = |d: &mut Doc, k: &str, v: Txt| {
                d.row(|r| {
                    r.text(muted(k).width(120));
                    r.text(v);
                });
            };
            fact(d, "Where", t(format!("github.com/{}/{}", s.owner, s.slug)).mono().elide());
            // Plain words: these are facts, not buttons.
            fact(d, "Type", match (s.mode == Mode::New, s.private) {
                (true, true) => t("New repo · private"),
                (true, false) => t("New repo · public").tone(doc::WARNING),
                (false, _) => t("Update to an existing repo"),
            });
            fact(d, "Version", t(if tag.is_empty() {
                "No release (code only)".to_string()
            } else if s.channel == Channel::Beta {
                format!("{tag} · {} (pre-release)", version::pre_name(&tag).unwrap_or("Beta"))
            } else {
                format!("{tag} · Stable")
            }));
            fact(d, "Commit", t(s.commit_msg.trim()).elide());
            if s.override_tests {
                fact(d, "Checks", t("They didn't pass; pushing anyway").tone(doc::WARNING));
            } else {
                // The short version; the checks card has the details.
                let line = review_checks_line(&tests);
                let tone = if line.starts_with("Skipped") { doc::MUTED } else { doc::SUCCESS };
                fact(d, "Checks", t(line).tone(tone));
            }
            fact(d, "Who gets this", t(match (&older_tag, tag.is_empty(), s.channel) {
                // Nobody has an older version of a new project.
                (None, false, _) if s.mode == Mode::New && s.private => "People you give access to the repo".to_string(),
                (None, false, _) if s.mode == Mode::New => "Anyone who finds the repo (its first release)".to_string(),
                (_, true, _) => "Nobody is offered an update (no version tag)".to_string(),
                (Some(n), _, _) => format!("Nobody: this counts as older than {n}"),
                (None, _, Channel::Beta) => "People who chose beta updates".to_string(),
                (None, _, Channel::Stable) => "Everyone using an older version".to_string(),
            }));
            let mut after = Vec::new();
            if !tag.is_empty() {
                if s.workflow_publishes == Some(true) {
                    after.push("the project's release workflow builds and publishes the release on GitHub");
                } else {
                    after.push("release created");
                }
            }
            if s.archive_after {
                after.push(if s.archive_move { "zip moved to the archive" } else { "zip copied to the archive" });
            }
            fact(d, "After", t(if after.is_empty() {
                "Nothing else".to_string()
            } else {
                util::capitalize(&after.join(" · "))
            }));
            if let Some(n) = &older_tag {
                d.space(4.0);
                d.banner(doc::WARNING, |d| {
                    d.text(format!("{tag} counts as older than {n}, so nobody on {n} will be offered it. That's only right for tagging an old fix."));
                    d.row(|r| {
                        r.tick(&mut sess.older_ack, "Push it anyway");
                    });
                });
            }
            if public_new {
                d.space(4.0);
                d.banner(doc::WARNING, |d| {
                    d.text("This creates a public repository: anyone can see this code.");
                    d.row(|r| {
                        r.tick(&mut sess.public_ack, "I understand this will be public");
                    });
                });
            }
        });
        d.card(|d| match &stage.changes {
            Some(c) if c.total() > 0 => {
                d.heading_with("Changed files", |r| r.text(muted(c.summary()).small()));
                let mut lines = Vec::new();
                for (list, sign) in [(&c.added, "+"), (&c.changed, "~"), (&c.removed, "−")] {
                    for f in list.iter() {
                        lines.push(format!("{sign} {f}"));
                    }
                }
                d.code(&lines.join("\n"), "Changed files");
            }
            Some(_) => {
                d.heading("Changed files");
                d.text("No file changes (a new version tag only).");
            }
            None => {
                d.heading("Files");
                d.text(format!(
                    "{} · {} (first push: everything is new).",
                    util::count(stage.files, "file"),
                    util::human_size(stage.size)
                ));
                let lines: Vec<String> = first_files
                    .iter()
                    .take(400)
                    .map(|f| format!("+ {f}"))
                    .collect();
                d.code(&lines.join("\n"), "Files");
            }
        });
        if !tag.is_empty() {
            d.card(|d| {
                d.heading("Release notes");
                match &notes {
                    Some(n) => {
                        d.text(muted(format!("From this project's CHANGELOG, under {tag}.")).small());
                        d.code(n.trim(), "Release notes");
                    }
                    None if s.workflow_publishes == Some(true) => {
                        d.text(muted("The project's release workflow writes them."));
                    }
                    None => {
                        d.text(muted(format!("No CHANGELOG entry for {tag}, so GitHub lists {}. Add a \"{tag}\" section to CHANGELOG.md to write your own.", if s.mode == Mode::New { "the commits" } else { "the commits since the last release" })));
                    }
                }
            });
        }
    }
}

impl App {
    /// What stops this project being pushed right now (empty: nothing).
    /// The bottom bar, the review page and the ready pop-up all use it.
    pub(super) fn push_blockers_now(&self) -> Vec<String> {
        self.blockers_for(&self.session)
    }

    /// The same for any project in the list (the list shows "Blocked").
    /// Cheap enough for every frame: the repo's tags are kept for a few
    /// seconds instead of asking git each time.
    pub(super) fn blockers_for(&self, s: &Session) -> Vec<String> {
        let Some(stage) = s.stage.as_deref() else {
            return vec!["Stage & check it first".into()];
        };
        let tags = self.tags_for(&s.slug);
        let mut blockers = pipeline::push_blockers(
            &self.config,
            stage,
            s.checks.as_deref(),
            !s.private && s.mode == Mode::New,
            s.override_tests,
        );
        if !self.env.ready() {
            blockers.push("Finish setup (sign in to GitHub)".into());
        }
        if s.outcome.is_none() {
            if let Err(e) = version::validate(&s.tag, s.channel, &self.config.tag_prefix, &tags) {
                blockers.push(e);
            }
        }
        if s.outcome.as_ref().is_some_and(|o| !o.nothing_to_push) && s.mode == Mode::New {
            blockers.push("Already pushed".into());
        }
        blockers
    }
}

/// The checks line on the review page: "Passed · 2 jobs (test, lint)"
/// rather than the checks card's full summary.
pub(super) fn review_checks_line(summary: &str) -> String {
    if summary.trim().is_empty() {
        return "Passed".into();
    }
    // Nothing ran: say so, not "Passed".
    if let Some(rest) = summary.trim().strip_prefix("Skipped") {
        let why = rest
            .trim_start_matches([':', ' '])
            .split(" · ")
            .next()
            .unwrap_or("")
            .trim();
        return if why.is_empty() {
            "Skipped".into()
        } else {
            format!("Skipped: {why}")
        };
    }
    if let Some((_, jobs)) = summary.split_once("jobs: ") {
        let names: Vec<&str> = jobs
            .split(", ")
            .map(|j| {
                j.trim()
                    .trim_end_matches(" passed")
                    .trim_end_matches(" skipped")
            })
            .filter(|j| !j.is_empty())
            .collect();
        return match names.len() {
            1 => format!("Passed · 1 job ({})", names[0]),
            n => format!("Passed · {n} jobs ({})", names.join(", ")),
        };
    }
    // How many tests says more than the commands that ran them.
    if let Some(c) = crate::re!(r"(\d+) (?:tests? )?passed")
        .captures_iter(summary)
        .last()
    {
        if let Ok(n) = c[1].parse::<usize>() {
            return format!("Passed · {}", util::count(n, "test"));
        }
    }
    let rest = summary.strip_prefix("Passed: ").unwrap_or(summary);
    let first = rest.split(" · ").next().unwrap_or(rest).trim();
    if first.is_empty() || first.eq_ignore_ascii_case("passed") {
        "Passed".into()
    } else {
        format!("Passed · {first}")
    }
}

#[cfg(test)]
mod review_tests {
    use super::review_checks_line;

    #[test]
    fn the_review_page_says_it_briefly() {
        assert_eq!(
            review_checks_line(
                "Passed: Ran 2 of 2 GitHub steps here · 1 passed · jobs: test passed, lint passed"
            ),
            "Passed · 2 jobs (test, lint)"
        );
        assert_eq!(
            review_checks_line("Passed: Ran 1 of 1 GitHub steps here · jobs: test passed"),
            "Passed · 1 job (test)"
        );
        assert_eq!(
            review_checks_line("Passed: cargo test · 12 passed"),
            "Passed · 12 tests"
        );
        assert_eq!(
            review_checks_line("Passed: make check"),
            "Passed · make check"
        );
        assert_eq!(review_checks_line(""), "Passed");
        // Nothing ran: never "Passed".
        assert_eq!(
            review_checks_line(
                "Skipped: no built-in checks for this kind of project yet (coming in 0.5)"
            ),
            "Skipped: no built-in checks for this kind of project yet (coming in 0.5)"
        );
    }
}
