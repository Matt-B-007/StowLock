// SPDX-License-Identifier: GPL-3.0-or-later
//! The App's action bar code (part of the StowLock window).
use super::*;

impl App {
    pub(super) fn log_drawer(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        let r = egui::CollapsingHeader::new(ui::muted("Log"))
            .id_salt("log")
            .open(Some(self.show_log))
            .show(ui, |ui| {
                // With several projects, this project's lines (and StowLock's own).
                let several = self.slot_count() > 1;
                let slug = self.session.slug.clone();
                ui.horizontal_wrapped(|ui| {
                    if ui::small_btn(ui, "Copy log").clicked() {
                        ui.ctx()
                            .copy_text(report::redact(&self.log.text(), &self.redact_ctx()));
                        self.toast("Log copied (personal details removed).");
                    }
                    if several {
                        ui::switch(ui, &mut self.log_all, "Every project's lines");
                    }
                });
                let only = (several && !self.log_all).then_some(slug);
                // The lines are made again only when the log or the filter
                // changes, not on every frame.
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
                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .stick_to_bottom(true)
                    .id_salt("logscroll")
                    .show(ui, |ui| {
                        for (level, line) in self.log_view.iter().flat_map(|(_, l)| l) {
                            let col = match level {
                                Level::Info => MUTED(),
                                Level::Warn => WARNING(),
                                Level::Error => ERROR(),
                            };
                            ui.label(ui::mono(line).size(ui::SMALL).color(col));
                        }
                    });
            });
        if r.header_response.clicked() {
            self.show_log = !self.show_log;
        }
    }

    /// The text side of the action bar: wraps inside its own width so it
    /// never runs under the button.
    pub(super) fn action_text(ui: &mut egui::Ui, button_w: f32, add: impl FnOnce(&mut egui::Ui)) {
        let w = (ui.available_width() - button_w - 16.0).max(120.0);
        ui.vertical(|ui| {
            ui.set_max_width(w);
            ui.set_min_width(w);
            add(ui);
        });
    }

    pub(super) fn action_bar(&mut self, root: &mut egui::Ui) {
        egui::Panel::bottom("actions")
            .frame(
                egui::Frame::new()
                    .fill(ui::CARD())
                    .inner_margin(egui::Margin::symmetric(16, 12))
                    .stroke(egui::Stroke::new(1.0_f32, BORDER())),
            )
            .show(root, |ui| {
                let s = self.session.clone();
                let busy = self.busy.clone();
                const BTN: f32 = 180.0;
                if s.resumed {
                    ui.label(ui::muted("Following GitHub's build of an earlier push."));
                    return;
                }
                if s.zip.is_none() && s.stage.is_none() {
                    let n = self.slot_count();
                    ui.label(ui::muted(if n > 0 {
                        format!("{n} project{} in the list. Add another zip, or pick one in the sidebar.", if n == 1 { "" } else { "s" })
                    } else {
                        "No project loaded.".to_string()
                    }));
                    return;
                }
                let name_ok = detect::name_problem(&s.slug).is_none();
                if s.archive_only {
                    ui.horizontal(|ui| {
                        Self::action_text(ui, BTN, |ui| {
                            ui.add(
                                egui::Label::new(ui::muted(format!(
                                    "Will file the zip under _archive/{}/. Nothing will be pushed.",
                                    s.slug
                                )))
                                .wrap(),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let ok = busy.is_none() && name_ok && s.zip.is_some();
                            if ui::primary_glow(ui, "Archive Zip", ok).clicked() {
                                self.archive_note_seen = true;
                                self.archive_only();
                            }
                        });
                    });
                    return;
                }
                let Some(_) = s.stage.as_ref() else {
                    let folder_ok = s.mode == Mode::Update
                        || !s.local_exists
                        || s.local_is_ours
                        || s.replace_local;
                    // Why the button can't be pressed, said beside it.
                    let why = if let Some(p) = detect::name_problem(&s.slug) {
                        Some(p)
                    } else if !folder_ok && s.deleted_on_github {
                        Some("This repo was deleted on GitHub: tick \"Create it again\" above, or type another name.".to_string())
                    } else if !folder_ok {
                        Some("A folder with this name already exists: tick \"Replace the existing folder\" above, or type another name.".to_string())
                    } else {
                        None
                    };
                    ui.horizontal(|ui| {
                        Self::action_text(ui, BTN, |ui| {
                            if let Some(b) = &busy {
                                self.busy_line(ui, b);
                            } else if let Some(why) = &why {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(ui::icon::CIRCLE_X).size(16.0).color(ERROR()));
                                    ui.add(egui::Label::new(RichText::new(why).color(ERROR())).wrap());
                                });
                            } else {
                                ui.add(
                                    egui::Label::new(ui::muted(
                                        "Unpack and check the project. Nothing goes to GitHub yet.",
                                    ))
                                    .wrap(),
                                );
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let ok = busy.is_none() && why.is_none();
                            if ui::primary_glow(ui, "Stage & check", ok).clicked() {
                                self.stage();
                            }
                        });
                    });
                    return;
                };
                let blockers = self.push_blockers_now();
                let pushed = s.outcome.as_ref().map(|o| !o.nothing_to_push).unwrap_or(false);
                // When the checks you started pass, go straight to the review.
                if s.review_when_ready && busy.is_none() && s.checks.is_some() {
                    self.session.review_when_ready = false;
                    if blockers.is_empty() && s.outcome.is_none() {
                        self.session.confirm = true;
                        self.session.confirm_at = Some(std::time::Instant::now());
                        self.session.public_ack = false;
                        self.session.older_ack = false;
                    }
                }
                if self.session.confirm {
                    self.review_bar(ui);
                    return;
                }
                ui.horizontal(|ui| {
                    Self::action_text(ui, BTN + 140.0, |ui| {
                        if let Some(b) = &busy {
                            self.busy_line(ui, b);
                        } else if pushed {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(ui::icon::CIRCLE_CHECK).size(16.0).color(ui::SUCCESS()));
                                ui.add(egui::Label::new(ui::semibold(
                                    format!("Pushed to github.com/{}/{}{}", s.owner, s.slug,
                                        s.outcome.as_ref().and_then(|o| o.tag.clone()).map(|t| format!(" · {t}")).unwrap_or_default()),
                                    ui::BODY,
                                )).truncate());
                            });
                        } else if s.checks.is_none() {
                            ui.label(ui::muted("The checks haven't run: Re-check tests the project before anything is pushed."));
                        } else if let Some(b) = blockers.first() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(ui::icon::CIRCLE_X).size(16.0).color(ERROR()));
                                ui.add(egui::Label::new(RichText::new(format!("Blocked: {b}")).color(ERROR())).wrap());
                            });
                            for more in blockers.iter().skip(1).take(2) {
                                ui.add(egui::Label::new(ui::muted(format!("Also: {more}")).size(ui::SMALL)).wrap());
                            }
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(ui::icon::CIRCLE_CHECK).size(16.0).color(ui::SUCCESS()));
                                ui.label(ui::semibold("Ready to push", ui::BODY).color(ui::SUCCESS()));
                                ui.label(ui::muted(format!("· github.com/{}/{}", s.owner, s.slug)).size(ui::SMALL));
                            });
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if pushed {
                            if ui::primary_glow(ui, "Add another zip…", busy.is_none()).clicked() {
                                self.pick_zip();
                            }
                            if ui::button(ui, ui::icon::EXTERNAL, "View on GitHub").clicked() {
                                let url = format!("https://github.com/{}/{}", s.owner, s.slug);
                                let _ = proc::xdg_open(&url);
                            }
                            return;
                        }
                        // Passed: the Ready card on the page has the push
                        // button (one place to push from). This one stays for
                        // pushing past a check, which goes through the review.
                        if self.checks_passed() || busy.is_some() || s.checks.is_none() {
                            return;
                        }
                        let ok = busy.is_none() && blockers.is_empty();
                        if ui::primary_glow(ui, &ui::with_icon(ui::icon::UPLOAD, "Review & push…"), ok).clicked() {
                            self.session.confirm = true;
                            self.session.confirm_at = Some(std::time::Instant::now());
                            self.session.public_ack = false;
                            self.session.older_ack = false;
                        }
                    });
                });
            });
    }

    /// What's running for this project, how long it's taken, and Cancel
    /// (named after the project when there are several).
    fn busy_line(&mut self, ui: &mut egui::Ui, busy: &str) {
        let several = self.slot_count() > 1;
        let slug = self.session.slug.clone();
        ui.horizontal(|ui| {
            // A steady mark: the card doing the work has the spinner.
            ui::mark(ui, ui::Mark::Busy, ACCENT());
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
                // A countdown from last time's checks; counting up on a
                // project's first check, or once past last time's length.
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
            ui.add(egui::Label::new(text).truncate());
            let cancel = if self.session.queued.is_some() {
                "Leave the line".to_string()
            } else if several {
                format!("Cancel {slug}")
            } else {
                "Cancel".to_string()
            };
            if ui::button(ui, "", &cancel).clicked() {
                self.cancel_current();
            }
        });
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
    fn review_bar(&mut self, ui: &mut egui::Ui) {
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
            let left = Duration::from_millis(500).saturating_sub(t.elapsed());
            ui.ctx().request_repaint_after(left);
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
        let mut close = false;
        let mut go = false;
        ui.horizontal(|ui| {
            Self::action_text(ui, 420.0, |ui| match waiting {
                Some(w) => {
                    ui.add(egui::Label::new(RichText::new(w).color(WARNING())).wrap());
                }
                None => {
                    ui.add(egui::Label::new(ui::muted("Ctrl+Enter pushes · Esc goes back")).wrap());
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
                let clicked =
                    ui::primary_glow(ui, &ui::with_icon(ui::icon::UPLOAD, &label), ready).clicked();
                let keyed =
                    ready && ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter));
                go = clicked || keyed;
                close = ui::button(ui, "", "Back").clicked();
            });
        });
        let esc = self.palette.is_none()
            && !self.show_shortcuts
            && ui.input(|i| i.key_pressed(egui::Key::Escape));
        if close || esc {
            self.session.confirm = false;
        }
        if go {
            self.session.confirm = false;
            self.push();
        }
    }

    /// The review page: everything about the push in one place, with the
    /// files that changed and the release notes.
    pub(super) fn review_page(&mut self, ui: &mut egui::Ui) {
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
        ui.add_space(8.0);
        ui::card_active(ui, true, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(r, egui::CornerRadius::same(8), ui::ACCENT_SOFT());
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    ui::icon::UPLOAD,
                    egui::FontId::proportional(18.0),
                    ACCENT(),
                );
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(ui::semibold("Ready to push", ui::HEADING));
                    ui.label(ui::muted("Check the details, then push.").size(ui::SMALL));
                });
            });
            ui.add_space(8.0);
            let col_w = (ui.available_width() - 150.0).max(160.0);
            egui::Grid::new("review")
                .num_columns(2)
                .spacing([14.0, 10.0])
                .max_col_width(col_w)
                .show(ui, |ui| {
                    ui.label(ui::muted("Where"));
                    ui.add(
                        egui::Label::new(ui::mono(format!("github.com/{}/{}", s.owner, s.slug)))
                            .truncate(),
                    );
                    ui.end_row();
                    ui.label(ui::muted("Type"));
                    // Plain words: these are facts, not buttons.
                    ui.label(match (s.mode == Mode::New, s.private) {
                        (true, true) => RichText::new("New repo · private"),
                        (true, false) => RichText::new("New repo · public").color(WARNING()),
                        (false, _) => RichText::new("Update to an existing repo"),
                    });
                    ui.end_row();
                    ui.label(ui::muted("Version"));
                    ui.label(if tag.is_empty() {
                        "No release (code only)".to_string()
                    } else if s.channel == Channel::Beta {
                        format!("{tag} · Beta (pre-release)")
                    } else {
                        format!("{tag} · Stable")
                    });
                    ui.end_row();
                    ui.label(ui::muted("Commit"));
                    ui.add(egui::Label::new(s.commit_msg.trim()).truncate());
                    ui.end_row();
                    ui.label(ui::muted("Checks"));
                    let tests = s
                        .checks
                        .as_ref()
                        .map(|c| c.tests.summary.clone())
                        .unwrap_or_default();
                    if s.override_tests {
                        ui.label(
                            RichText::new(format!(
                                "{} Checks didn't pass, pushing anyway",
                                ui::icon::TRIANGLE_ALERT
                            ))
                            .color(WARNING()),
                        );
                    } else {
                        // The short version; the checks card has the details.
                        let line = review_checks_line(&tests);
                        let (icon, color) = if line.starts_with("Skipped") {
                            (ui::icon::INFO, MUTED())
                        } else {
                            (ui::icon::CIRCLE_CHECK, ui::SUCCESS())
                        };
                        ui.add(
                            egui::Label::new(RichText::new(format!("{icon} {line}")).color(color))
                                .wrap(),
                        );
                    }
                    ui.end_row();
                    ui.label(ui::muted("Who gets this"));
                    ui.add(
                        egui::Label::new(match (&older_tag, tag.is_empty(), s.channel) {
                            (_, true, _) => {
                                "Nobody is offered an update (no version tag)".to_string()
                            }
                            (Some(n), _, _) => format!("Nobody: this counts as older than {n}"),
                            (None, _, Channel::Beta) => {
                                "People on the Beta update channel".to_string()
                            }
                            (None, _, Channel::Stable) => {
                                "Everyone using an older version".to_string()
                            }
                        })
                        .wrap(),
                    );
                    ui.end_row();
                    ui.label(ui::muted("After"));
                    let mut after = Vec::new();
                    if !tag.is_empty() {
                        if s.workflow_publishes == Some(true) {
                            after.push("the project's release workflow builds and publishes the release on GitHub");
                        } else {
                            after.push("release created");
                        }
                    }
                    if s.archive_after {
                        after.push(if s.archive_move {
                            "zip moved to the archive"
                        } else {
                            "zip copied to the archive"
                        });
                    }
                    ui.add(
                        egui::Label::new(if after.is_empty() {
                            "Nothing else".to_string()
                        } else {
                            util::capitalize(&after.join(" · "))
                        })
                        .wrap(),
                    );
                    ui.end_row();
                });
            if let Some(n) = &older_tag {
                ui.add_space(4.0);
                ui::banner(ui, WARNING(), |ui| {
                    ui.add(egui::Label::new(format!("{tag} counts as older than {n}, so nobody on {n} will be offered it. That's only right for tagging an old fix.")).wrap());
                    ui::tick(ui, &mut self.session.older_ack, "Push it anyway");
                });
            }
            if public_new {
                ui.add_space(4.0);
                ui::banner(ui, WARNING(), |ui| {
                    ui.add(
                        egui::Label::new(
                            "This creates a public repository: anyone can see this code.",
                        )
                        .wrap(),
                    );
                    ui::tick(
                        ui,
                        &mut self.session.public_ack,
                        "I understand this will be public",
                    );
                });
            }
        });
        ui.add_space(8.0);
        ui::card(ui, |ui| match &stage.changes {
            Some(c) if c.total() > 0 => {
                ui.horizontal_wrapped(|ui| {
                    ui::section_title(ui, "CHANGED FILES");
                    ui.label(ui::muted(c.summary()).size(ui::SMALL));
                });
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .id_salt("review_files")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (list, sign, col) in [
                            (&c.added, "+", ui::SUCCESS()),
                            (&c.changed, "~", WARNING()),
                            (&c.removed, "−", ERROR()),
                        ] {
                            for f in list.iter() {
                                ui.add(
                                    egui::Label::new(
                                        ui::mono(format!("{sign} {f}")).size(ui::SMALL).color(col),
                                    )
                                    .truncate(),
                                );
                            }
                        }
                    });
            }
            Some(_) => {
                ui::section_title(ui, "CHANGED FILES");
                ui.label("No file changes (a new version tag only).");
            }
            None => {
                ui::section_title(ui, "FILES");
                ui.label(format!(
                    "{} files · {} (first push: everything is new).",
                    stage.files,
                    util::human_size(stage.size)
                ));
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .id_salt("review_files")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for f in &first_files {
                            ui.add(
                                egui::Label::new(
                                    ui::mono(format!("+ {f}"))
                                        .size(ui::SMALL)
                                        .color(ui::SUCCESS()),
                                )
                                .truncate(),
                            );
                        }
                    });
            }
        });
        if !tag.is_empty() {
            ui.add_space(8.0);
            ui::card(ui, |ui| {
                ui::section_title(ui, "RELEASE NOTES");
                match &notes {
                    Some(n) => {
                        ui.label(
                            ui::muted(format!("From this project's CHANGELOG, under {tag}."))
                                .size(ui::SMALL),
                        );
                        egui::ScrollArea::vertical()
                            .max_height(180.0)
                            .id_salt("review_notes")
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(n.trim()).size(ui::SMALL))
                                        .wrap(),
                                );
                            });
                    }
                    None if s.workflow_publishes == Some(true) => {
                        ui.add(
                            egui::Label::new(ui::muted(
                                "The project's release workflow writes them.",
                            ))
                            .wrap(),
                        );
                    }
                    None => {
                        ui.add(egui::Label::new(ui::muted(format!("No CHANGELOG entry for {tag}, so GitHub lists the commits since the last release. Add a \"{tag}\" section to CHANGELOG.md to write your own."))).wrap());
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
            "Passed · cargo test"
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
