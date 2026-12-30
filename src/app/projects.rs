// SPDX-License-Identifier: GPL-3.0-or-later
//! Projects (home), saved earlier attempts, and the rows of releases.
use super::*;

impl App {
    /// Home: what you're working on, everything else, and a place to drop a
    /// zip.
    pub(super) fn projects_tab(&mut self, d: &mut Doc, hovering: bool) {
        self.error_card(d);
        self.rust_notice(d);
        if self.setting_up() {
            self.setup_page(d);
            return;
        }
        if self.projects.is_empty() && self.slot_count() == 0 {
            self.welcome(d, hovering);
            self.saved_attempts(d);
            return;
        }
        let (mut refresh, mut archive, mut releases, mut add) = (false, false, false, false);
        d.title_with(
            "Projects",
            &format!(
                "Everything in {} and on GitHub.",
                util::tilde(&self.config.workspace())
            ),
            |r| add = r.button_icon(ui::icon::PLUS, "Load a zip…"),
        );
        d.space(8.0);
        self.working_on(d);
        let rest = self.everything_else(d);
        let today = self.history.today().len();
        d.space(4.0);
        d.row_wrap(|r| {
            releases = r.button_icon(
                ui::icon::HISTORY,
                &match today {
                    0 => "All releases".to_string(),
                    n => format!("All releases · {n} today"),
                },
            );
            archive = r.button("Open archive");
            refresh = r.add(
                B::button("Refresh")
                    .icon(ui::icon::REFRESH)
                    .tip("Look in the workspace and on GitHub again"),
            );
        });
        self.saved_attempts(d);
        d.space(8.0);
        d.card_active(hovering, |d| {
            d.space(6.0);
            d.text(
                if hovering {
                    t("Drop the zip to load it")
                } else {
                    muted("Drop a project zip anywhere in this window")
                }
                .center(),
            );
            d.space(6.0);
        });
        if add {
            self.pick_zip();
        }
        if releases {
            self.tab = Tab::History;
        }
        if refresh {
            self.refresh_projects();
            self.refresh_project_owners(true);
        }
        if archive {
            let _ = std::fs::create_dir_all(self.config.archive_root());
            let _ = proc::xdg_open(&self.config.archive_root().display().to_string());
        }
        if let Some((p, check)) = rest {
            if check {
                self.load_project(&p);
            } else if let Some(v) = self
                .slot_views()
                .into_iter()
                .find(|v| v.slug.eq_ignore_ascii_case(&p.slug))
            {
                // Being worked on already: that page, as it is.
                self.select_slot(v.id);
            } else {
                self.open_project(&p);
            }
        }
    }

    /// The projects not being worked on, newest push first. What to open,
    /// and whether to check it straight away.
    fn everything_else(&mut self, d: &mut Doc) -> Option<(ProjectInfo, bool)> {
        let saved = self.saved_projects();
        let active = self.slot_views();
        let gone_of = |a: &App, p: &ProjectInfo| {
            a.gone_from_github(p) && !saved.get(&p.slug).keep_without_github
        };
        let mut list: Vec<ProjectInfo> = self
            .projects
            .iter()
            .filter(|p| {
                gone_of(self, p) || !active.iter().any(|v| v.slug.eq_ignore_ascii_case(&p.slug))
            })
            .cloned()
            .collect();
        if list.is_empty() {
            return None;
        }
        list.sort_by(|a, b| b.last_push.cmp(&a.last_push).then(a.slug.cmp(&b.slug)));
        let title = if active.is_empty() {
            "Your projects"
        } else {
            "Everything else"
        };
        let mut load: Option<(ProjectInfo, bool)> = None;
        let mut trash: Option<ProjectInfo> = None;
        let mut keep: Option<String> = None;
        let mut open_url: Option<String> = None;
        let mut ask_trash: Option<Option<String>> = None;
        let mut expand: Option<String> = None;
        let idle = self.busy.is_none();
        let confirm_trash = self.confirm_trash_project.clone();
        let expanded = self.expanded_project.clone();
        let archive_root = self.config.archive_root();
        let gones: Vec<bool> = list.iter().map(|p| gone_of(self, p)).collect();
        d.card(|d| {
            d.heading(&format!("{title} · {}", list.len()));
            for (i, (p, gone)) in list.iter().zip(gones).enumerate() {
                if i > 0 {
                    d.divider();
                }
                let more = expanded.as_deref() == Some(p.slug.as_str());
                d.row(|r| {
                    r.text(t(&p.slug).strong().elide().tip(&p.slug));
                    r.badge(p.stack.name(), doc::ACCENT);
                    if gone {
                        r.badge("Not on GitHub anymore", doc::ERROR);
                    } else {
                        r.badge(&p.badge, badge_tone(&p.badge));
                    }
                    r.fill();
                    if r.add(
                        B::button("Open")
                            .name(format!("Open {}", p.slug))
                            .tip("Its page: its releases, and checking and pushing what's in its folder"),
                    ) {
                        load = Some((p.clone(), false));
                    }
                    let label = if more { "Less" } else { "More" };
                    if r.add(B::button(label).name(format!("{label} about {}", p.slug))) {
                        expand = Some(p.slug.clone());
                    }
                });
                if gone {
                    d.text(muted("Its repo was deleted on GitHub. The folder and its history are still on this computer."));
                    d.row_wrap(|r| {
                        if confirm_trash.as_deref() == Some(p.slug.as_str()) {
                            if r.add(B::danger(&format!("Move {} to the Trash", p.slug))) {
                                trash = Some(p.clone());
                            }
                            if r.button("Cancel") {
                                ask_trash = Some(None);
                            }
                        } else if r.add(
                            B::button("Remove the folder…")
                                .icon(ui::icon::TRASH)
                                .name(format!("Remove the folder of {}", p.slug))
                                .tip("Moves it to the Trash, so it can be restored"),
                        ) {
                            ask_trash = Some(Some(p.slug.clone()));
                        }
                        if r.add(
                            B::button("Push it again as a new repo")
                                .icon(ui::icon::UPLOAD)
                                .enabled(idle)
                                .tip("Creates the repo on GitHub again, with this folder's history"),
                        ) {
                            load = Some((p.clone(), true));
                        }
                        if r.add(B::button("Keep it").tip("Stop flagging this folder")) {
                            keep = Some(p.slug.clone());
                        }
                    });
                }
                let mut facts = Vec::new();
                if let Some(lp) = &p.last_push {
                    facts.push(format!("Last push {}", crate::clock::iso(lp)));
                }
                if let Some(t) = &p.last_tag {
                    facts.push(format!("Latest tag {t}"));
                }
                facts.push(util::count(p.archives, "archived zip"));
                d.text(muted(facts.join(" · ")).small());
                if !more {
                    continue;
                }
                d.row_wrap(|r| {
                    if r.add(B::button("Open folder").icon(ui::icon::FOLDER_OPEN).name(format!("Open the folder of {}", p.slug))) {
                        open_url = Some(p.dir.display().to_string());
                    }
                    if let Some(url) = &p.remote {
                        if r.add(B::button("View on GitHub").icon(ui::icon::EXTERNAL).name(format!("View {} on GitHub", p.slug))) {
                            open_url = Some(
                                url.trim_end_matches(".git")
                                    .replace("git@github.com:", "https://github.com/"),
                            );
                        }
                    }
                    if p.archives > 0 && r.add(B::button("Open archive").icon(ui::icon::ARCHIVE).name(format!("Open the archive of {}", p.slug))) {
                        open_url = Some(archive_root.join(&p.slug).display().to_string());
                    }
                });
            }
        });
        if let Some(slug) = expand {
            self.expanded_project = (expanded.as_ref() != Some(&slug)).then_some(slug);
        }
        if let Some(a) = ask_trash {
            self.confirm_trash_project = a;
        }
        if let Some(u) = open_url {
            let _ = proc::xdg_open(&u);
        }
        if let Some(p) = trash {
            self.confirm_trash_project = None;
            match self.pctx().trash(&p.dir) {
                Ok(_) => {
                    self.log
                        .info("projects", &format!("Moved {} to the Trash", p.slug));
                    self.toast(&format!("Moved {} to the Trash", p.slug));
                }
                Err(e) => self.fail(&e, "projects"),
            }
            self.refresh_projects();
        }
        if let Some(slug) = keep {
            let _ = ProjectsState::update(&self.paths, &slug, |s| s.keep_without_github = true);
        }
        load
    }

    /// Saved earlier attempts, folded to a line (with how many are new).
    fn saved_attempts(&mut self, d: &mut Doc) {
        if self.attempts.is_empty() {
            return;
        }
        d.space(8.0);
        let mut about = util::count(self.attempts.len(), "staging");
        about.push_str(" never pushed");
        match self.unseen_attempts() {
            0 => {}
            n => about.push_str(&format!(" · {n} new")),
        }
        if self.folded(d, "attempts", "Saved earlier attempts", &about) {
            self.attempts_card(d);
        }
    }

    /// A project's releases, on its own page: the newest few, or all.
    pub(super) fn project_releases(&mut self, d: &mut Doc) {
        const SHOWN: usize = 5;
        let slug = self.session.slug.clone();
        let list: Vec<PushRecord> = self
            .history
            .pushes
            .iter()
            .rev()
            .filter(|r| r.slug.eq_ignore_ascii_case(&slug))
            .cloned()
            .collect();
        let Some(last) = list.first() else { return };
        let mut sum = match &last.tag {
            Some(tag) => format!("{tag} · {}", last.when()),
            None => last.when(),
        };
        if list.len() > 1 {
            sum.push_str(&format!(" · {} earlier", list.len() - 1));
        }
        // Open when that's what the page was opened for.
        let quiet = !self.session.looking;
        if self.fold_section(d, "releases", "Releases", &sum, quiet) {
            return;
        }
        let all = self.folds.contains("releases-all");
        let mut toggle = false;
        d.card(|d| {
            d.heading("Releases");
            for r in list.iter().take(if all { list.len() } else { SHOWN }) {
                self.release_row(d, r, false);
            }
            if list.len() > SHOWN {
                d.row(|r| {
                    let label = if all {
                        "Show fewer".to_string()
                    } else {
                        format!("Show all {}", list.len())
                    };
                    toggle = r.add(B::link(&label).flush());
                    r.fill();
                });
            }
        });
        if toggle {
            self.toggle_fold("releases-all");
        }
    }

    /// Projects > Saved earlier attempts: stagings that were never pushed,
    /// with Restore and Delete (Delete asks first).
    pub(super) fn attempts_card(&mut self, d: &mut Doc) {
        // Seen now: the sidebar's "new" count clears.
        if let Some(newest) = self.attempts.iter().map(|a| a.when.clone()).max() {
            if newest > self.config.attempts_seen {
                self.config.attempts_seen = newest;
            }
        }
        let mut action: Option<(usize, bool)> = None;
        let (mut clear_all, mut ask_clear, mut keep_all) = (false, false, false);
        let mut ask_delete: Option<Option<usize>> = None;
        let confirming_all = self.confirm_clear_attempts;
        let confirming = self.confirm_delete_attempt;
        let attempts = self.attempts.clone();
        let days = self.config.attempt_days;
        d.card(|d| {
            d.heading_with(&format!("Saved earlier attempts · {}", attempts.len()), |r| {
                if confirming_all {
                    clear_all = r.add(B::danger("Clear them all"));
                    keep_all = r.button("Keep");
                } else {
                    ask_clear = r.danger(ui::icon::TRASH, "Clear all…");
                }
            });
            d.text(muted(format!(
                "Stagings that never got pushed. StowLock keeps the newest {} per project, clears a project's once a newer version is pushed, and clears any older than {days} days (Settings). Folders go to the Trash, so nothing is lost for good.",
                crate::attempts::KEEP_PER_PROJECT
            )).small());
            d.space(4.0);
            for (i, a) in attempts.iter().enumerate() {
                d.inset(|d| {
                    d.row(|r| {
                        r.text(t(&a.project).strong().elide());
                        r.text(muted(format!("{} · {}", nice_stamp(&a.when), a.where_kept())).small().elide());
                        r.fill();
                        if confirming == Some(i) {
                            if r.add(B::danger("Delete it")) {
                                action = Some((i, false));
                            }
                            if r.button("Keep") {
                                ask_delete = Some(None);
                            }
                        } else {
                            if r.add(B::button("Restore").icon(ui::icon::ROTATE_CCW).name(format!("Restore {} from {}", a.project, nice_stamp(&a.when)))) {
                                action = Some((i, true));
                            }
                            if r.add(B::button("Delete…").icon(ui::icon::TRASH).name(format!("Delete {} from {}", a.project, nice_stamp(&a.when)))) {
                                ask_delete = Some(Some(i));
                            }
                        }
                    });
                });
            }
        });
        if ask_clear {
            self.confirm_clear_attempts = true;
        }
        if keep_all {
            self.confirm_clear_attempts = false;
        }
        if let Some(a) = ask_delete {
            self.confirm_delete_attempt = a;
        }
        if clear_all {
            self.confirm_clear_attempts = false;
            let ctx = self.pctx();
            let all = self.attempts.clone();
            let n = all
                .iter()
                .filter(|a| crate::attempts::delete(a, |p| ctx.trash(p)).is_ok())
                .count();
            let msg = format!("Cleared {}", util::count(n, "saved attempt"));
            self.log.info("attempts", &msg);
            self.toast(&msg);
            self.refresh_attempts();
            self.refresh_projects();
        }
        if let Some((i, restore)) = action {
            self.confirm_delete_attempt = None;
            let a = self.attempts[i].clone();
            let ws = self.config.workspace();
            let r = if restore {
                crate::attempts::restore(&a, &ws)
            } else {
                let ctx = self.pctx();
                crate::attempts::delete(&a, |p| ctx.trash(p))
            };
            match r {
                Ok(msg) => {
                    self.log.info("attempts", &msg);
                    self.toast(&msg);
                }
                Err(e) => self.fail(&e, "attempts"),
            }
            self.refresh_attempts();
            self.refresh_projects();
        }
    }

    // ------------------------------------------------------------ windows

    pub(super) fn windows(&mut self, m: &mut Pop) {
        if self.show_uninstall {
            self.uninstall_window(m);
        }
    }

    /// One push: with its project's name in All releases, with its day on the
    /// project's own page.
    pub(super) fn release_row(&mut self, d: &mut Doc, rec: &PushRecord, named: bool) {
        // Padded so the names line up ("7:59 PM" and "10:05 AM").
        let time = rec.time();
        let w = if time.ends_with('M') { 8 } else { 5 };
        let watching = rec.tag.as_ref().and_then(|tag| {
            self.build
                .as_ref()
                .filter(|w| w.slug == rec.slug && w.tag.as_deref() == Some(tag.as_str()))
                .cloned()
        });
        let can_delete = self.deleting_release.is_none();
        let (mut open, mut ask) = (false, false);
        let narrow = d.width() < 640.0;
        d.row(|r| {
            if named {
                r.text(
                    t(format!("{time:>w$}"))
                        .mono()
                        .muted()
                        .width(if w == 8 { 72 } else { 48 }),
                );
                open = r.add(B::link(&rec.slug).name(format!("View {} on GitHub", rec.slug)));
            } else {
                let what = rec.tag.as_deref().unwrap_or("No version");
                r.text(muted(rec.when()).small().width(140));
                open = r.add(B::link(what).name(format!("View {what} on GitHub")));
            }
            if let Some(tag) = rec.tag.as_ref().filter(|_| named) {
                r.badge(
                    tag,
                    if rec.channel == "beta" {
                        doc::WARNING
                    } else {
                        doc::SUCCESS
                    },
                );
            }
            // (In a small window the rest needs the room.)
            if !narrow {
                r.muted(format!("{} · {}", rec.mode, rec.visibility));
            }
            if let Some(w) = &watching {
                use crate::github::Build;
                let (txt, tone) = match &w.status {
                    None | Some(Build::Running { .. }) => ("building on GitHub…", doc::MUTED),
                    Some(Build::Passed { .. }) => ("built", doc::SUCCESS),
                    Some(Build::Failed { .. }) => ("build failed", doc::ERROR),
                    Some(Build::Cancelled { .. }) => ("build cancelled", doc::WARNING),
                    Some(Build::Lost { .. }) => ("build not followed", doc::MUTED),
                    Some(Build::None) => ("", doc::MUTED),
                };
                if !txt.is_empty() {
                    r.text(t(txt).small().tone(tone));
                }
            }
            r.fill();
            if rec.tag.is_some() && can_delete {
                ask = r.add(
                    B::small(if narrow {
                        "Delete…"
                    } else {
                        "Delete release…"
                    })
                    .name(format!(
                        "Delete release {} {}",
                        rec.slug,
                        rec.tag.clone().unwrap_or_default()
                    )),
                );
            }
        });
        if open {
            let _ = proc::xdg_open(&rec.github_url);
        }
        if ask {
            if let Some(tag) = &rec.tag {
                self.deleting_release = Some((
                    rec.owner.clone(),
                    rec.slug.clone(),
                    tag.clone(),
                    String::new(),
                ));
            }
        }
        if let Some((owner, slug, tag, mut typed)) = self.deleting_release.clone() {
            if slug == rec.slug && rec.tag.as_deref() == Some(tag.as_str()) {
                let (mut go, mut cancel) = (false, false);
                d.banner(doc::ERROR, |d| {
                    d.text(format!("Delete the release {tag} and its tag from GitHub? Your code and commits stay. Type {tag} to confirm."));
                    d.row(|r| {
                        r.input_width("Type the tag to confirm", &mut typed, &tag, 160);
                        let ok = typed.trim() == tag;
                        go = r.add(B::danger("Delete release").enabled(ok));
                        cancel = r.button("Cancel");
                    });
                });
                if go {
                    self.fix_release(false, owner, slug, tag, false);
                }
                if cancel {
                    self.deleting_release = None;
                } else if let Some(dr) = self.deleting_release.as_mut() {
                    dr.3 = typed;
                }
            }
        }
    }
}

/// A badge's colour: a pre-release or something to push stands out.
fn badge_tone(badge: &str) -> doc::Tone {
    if ["Beta ", "Alpha ", "Release candidate "]
        .iter()
        .any(|w| badge.starts_with(w))
    {
        doc::WARNING
    } else if badge.starts_with("Pushed") || badge == "On GitHub" {
        doc::SUCCESS
    } else if badge == "Local changes" {
        doc::ERROR
    } else {
        doc::MUTED
    }
}
