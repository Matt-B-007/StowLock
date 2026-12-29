// SPDX-License-Identifier: GPL-3.0-or-later
//! The Projects screen, saved earlier attempts, and History's rows.
use super::*;

impl App {
    pub(super) fn projects_tab(&mut self, d: &mut Doc) {
        let (mut refresh, mut archive) = (false, false);
        let line = util::count(self.projects.len(), "project");
        d.row(|r| {
            r.muted(line);
            r.fill();
            archive = r.button("Open archive");
            refresh = r.button_icon(ui::icon::REFRESH, "Refresh");
        });
        d.space(4.0);
        if refresh {
            self.refresh_projects();
            self.refresh_project_owners(true);
        }
        if archive {
            let _ = std::fs::create_dir_all(self.config.archive_root());
            let _ = proc::xdg_open(&self.config.archive_root().display().to_string());
        }
        // GitHub's build of the last push, while it runs.
        if let Some(w) = self.build.clone().filter(|w| {
            !w.dismissed && matches!(w.status, None | Some(crate::github::Build::Running { .. }))
        }) {
            let left = self.build_countdown();
            let mut show = false;
            d.card_active(true, |d| {
                d.row(|r| {
                    r.icon(ui::icon::TIMER, doc::ACCENT);
                    r.text(
                        t(match &left {
                            Some(l) => format!("GitHub is building {} · {l} left, about", w.slug),
                            None => format!("GitHub is building {}", w.slug),
                        })
                        .strong(),
                    );
                    r.fill();
                    show = r.button("Open on Stage");
                });
            });
            if show {
                self.tab = Tab::Stage;
            }
        }
        let today = self.history.today();
        if !today.is_empty() {
            let mut open: Option<String> = None;
            d.card(|d| {
                d.heading("Pushed today");
                d.row(|r| {
                    for rec in &today {
                        if r.add(
                            B::small(&rec.chip()).name(format!("View {} on GitHub", rec.chip())),
                        ) {
                            open = Some(rec.github_url.clone());
                        }
                    }
                    r.fill();
                });
            });
            if let Some(u) = open {
                let _ = proc::xdg_open(&u);
            }
        }
        if self.projects.is_empty() {
            d.space(20.0);
            d.text(muted("No projects yet. Stage a zip to create your first one.").center());
            return;
        }
        let mut load: Option<ProjectInfo> = None;
        let mut trash: Option<ProjectInfo> = None;
        let mut keep: Option<String> = None;
        let mut open_url: Option<String> = None;
        let mut ask_trash: Option<Option<String>> = None;
        let saved = self.saved_projects();
        let active = self.slot_views();
        let mut show: Option<u64> = None;
        let idle = self.busy.is_none();
        let confirm_trash = self.confirm_trash_project.clone();
        let archive_root = self.config.archive_root();
        for p in self.projects.clone().iter() {
            let gone = self.gone_from_github(p) && !saved.get(&p.slug).keep_without_github;
            // In the list on Stage now: say where it is, with a way there.
            let here = active
                .iter()
                .find(|v| v.slug.eq_ignore_ascii_case(&p.slug))
                .cloned();
            d.card(|d| {
                d.row(|r| {
                    r.text(t(&p.slug).mono().heading().elide().tip(&p.slug));
                    r.badge(p.stack.name(), doc::ACCENT);
                    let tone = if ["Beta ", "Alpha ", "Release candidate "]
                        .iter()
                        .any(|w| p.badge.starts_with(w))
                    {
                        doc::WARNING
                    } else if p.badge.starts_with("Pushed") || p.badge == "On GitHub" {
                        doc::SUCCESS
                    } else if p.badge == "Local changes" {
                        doc::ERROR
                    } else {
                        doc::MUTED
                    };
                    if gone {
                        r.badge("Not on GitHub anymore", doc::ERROR);
                    } else {
                        r.badge(&p.badge, tone);
                    }
                    r.fill();
                });
                // (A finished one opens from its folder, with the button below.)
                let live = here.as_ref().filter(|v| v.state != slots::SlotState::Done);
                if let Some(v) = &live {
                    d.row(|r| {
                        r.orb(v.state.light());
                        r.text(t(format!("Active: {}", v.state.words())).tone(v.state.tone()));
                        if r.add(B::small("Open on Stage").name(format!("Open {} on Stage", p.slug))) {
                            show = Some(v.id);
                        }
                        r.fill();
                    });
                }
                if gone {
                    d.text(muted("Its repo was deleted on GitHub. The folder and its history are still on this computer."));
                    d.row(|r| {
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
                            load = Some(p.clone());
                        }
                        if r.add(B::button("Keep it").tip("Stop flagging this folder")) {
                            keep = Some(p.slug.clone());
                        }
                    });
                }
                let mut facts = Vec::new();
                if let Some(t) = &p.last_tag {
                    facts.push(format!("Latest tag {t}"));
                }
                if let Some(lp) = &p.last_push {
                    facts.push(format!("Last push {}", crate::clock::iso(lp)));
                }
                facts.push(util::count(p.archives, "archived zip"));
                d.text(muted(facts.join(" · ")));
                d.row(|r| {
                    if r.add(B::button("Open folder").name(format!("Open the folder of {}", p.slug))) {
                        open_url = Some(p.dir.display().to_string());
                    }
                    if let Some(url) = &p.remote {
                        if r.add(B::button("View on GitHub").name(format!("View {} on GitHub", p.slug))) {
                            open_url = Some(
                                url.trim_end_matches(".git")
                                    .replace("git@github.com:", "https://github.com/"),
                            );
                        }
                    }
                    if p.archives > 0 && r.add(B::button("Open archive").name(format!("Open the archive of {}", p.slug))) {
                        open_url = Some(archive_root.join(&p.slug).display().to_string());
                    }
                    if live.is_none() && r.add(
                        B::button("Open on Stage")
                            .enabled(idle)
                            .name(format!("Open {} on Stage", p.slug))
                            .tip("From its folder, to try it, check it and push edits made by hand"),
                    ) {
                        load = Some(p.clone());
                    }
                });
            });
        }
        if let Some(a) = ask_trash {
            self.confirm_trash_project = a;
        }
        if let Some(u) = open_url {
            let _ = proc::xdg_open(&u);
        }
        if let Some(id) = show {
            self.select_slot(id);
        }
        if let Some(p) = load {
            self.load_project(&p);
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
        self.attempts_card(d);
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
        if self.attempts.is_empty() {
            return;
        }
        d.space(8.0);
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

    pub(super) fn today_row(&mut self, d: &mut Doc, rec: &PushRecord) {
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
        d.row(|r| {
            r.text(t(format!("{time:>w$}")).mono().muted());
            open = r.add(B::link(&rec.slug).name(format!("View {} on GitHub", rec.slug)));
            if let Some(tag) = &rec.tag {
                r.badge(
                    tag,
                    if rec.channel == "beta" {
                        doc::WARNING
                    } else {
                        doc::SUCCESS
                    },
                );
            }
            r.muted(format!("{} · {}", rec.mode, rec.visibility));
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
                ask = r.add(B::small("Delete release…").name(format!(
                    "Delete release {} {}",
                    rec.slug,
                    rec.tag.clone().unwrap_or_default()
                )));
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
