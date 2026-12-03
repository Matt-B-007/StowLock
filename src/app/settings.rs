// SPDX-License-Identifier: GPL-3.0-or-later
//! The App's settings code (part of the StowLock window).
use super::*;

/// The Settings sections, in the order they're on the page.
const SETTINGS_SECTIONS: [&str; 8] = [
    "Updates",
    "Appearance",
    "GitHub account",
    "Folders & defaults",
    "Checks",
    "Privacy",
    "Help",
    "About",
];

/// Text boxes in Settings are all this wide, so they line up.
const FIELD_W: f32 = 300.0;

impl App {
    /// Scroll to this place when its section was picked from the list, and
    /// note which section is at the top of the page (for the list's
    /// highlight).
    pub(super) fn jump_here(&mut self, ui: &mut egui::Ui, name: &'static str) {
        if self.settings_jump == Some(name) {
            ui.scroll_to_cursor(Some(egui::Align::TOP));
            self.settings_jump = None;
        }
        if let Some(p) = self.settings_picked {
            // The section you clicked stays lit until you scroll yourself.
            self.settings_seen = p;
        } else if ui.cursor().top() <= ui.clip_rect().top() + 80.0 || self.settings_seen.is_empty()
        {
            self.settings_seen = name;
        }
    }

    /// The Settings sections down the left, beside the page (in a wide
    /// window).
    pub(super) fn settings_nav(&mut self, ui: &mut egui::Ui) {
        ui::title(ui, "Settings", "");
        ui.label(ui::muted("Saved as you change them").size(ui::SMALL));
        ui.add_space(14.0);
        for s in SETTINGS_SECTIONS {
            let on = self.settings_seen == s;
            let text = if on {
                ui::semibold(s, ui::BODY).color(TEXT())
            } else {
                RichText::new(s).size(ui::BODY).color(MUTED())
            };
            let b = egui::Button::new(text)
                .fill(if on {
                    ui::CONTROL()
                } else {
                    egui::Color32::TRANSPARENT
                })
                .stroke(egui::Stroke::NONE)
                .min_size(egui::vec2(ui.available_width(), 34.0));
            let r = ui.add(b);
            if r.clicked() {
                self.settings_jump = Some(s);
                self.settings_picked = Some(s);
            }
        }
        // Scrolling by hand: the highlight follows the page again.
        if ui.ctx().input(|i| i.smooth_scroll_delta.y != 0.0) && self.settings_jump.is_none() {
            self.settings_picked = None;
        }
    }

    /// Help: shortcuts, the tour, bug reports, what's new (what the Help menu had).
    fn help_card(&mut self, ui: &mut egui::Ui) {
        self.jump_here(ui, "Help");
        let mut cmd = None;
        ui::card(ui, |ui| {
            ui::section_title(ui, "Help");
            ui.horizontal_wrapped(|ui| {
                if ui::button(ui, ui::icon::SEARCH, "Find a command  Ctrl+K").clicked() {
                    self.palette = Some(help::Palette::default());
                }
                if ui::button(ui, ui::icon::KEYBOARD, "Keyboard shortcuts  F1").clicked() {
                    cmd = Some(help::Cmd::Shortcuts);
                }
                if ui::button(ui, ui::icon::PLAY, "Take the tour").clicked() {
                    cmd = Some(help::Cmd::Tour);
                }
                if ui::button(ui, ui::icon::BUG, "Write a bug report").clicked() {
                    cmd = Some(help::Cmd::Go(Tab::Report));
                }
                if ui::button(ui, ui::icon::EXTERNAL, "What's new").clicked() {
                    let _ = proc::xdg_open(&format!(
                        "https://github.com/{}/releases",
                        crate::config::UPDATE_REPO
                    ));
                }
            });
        });
        if let Some(c) = cmd {
            self.run_cmd(c);
        }
    }

    pub(super) fn settings_screen(&mut self, ui: &mut egui::Ui) {
        // In a narrow window the sections are a row of links at the top;
        // otherwise they're down the left (drawn by the window).
        if !self.settings_side {
            ui::title(ui, "Settings", "Saved as you change them");
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for s in SETTINGS_SECTIONS {
                    if ui.selectable_label(false, s).clicked() {
                        self.settings_jump = Some(s);
                    }
                }
            });
            ui.add_space(8.0);
        }
        self.appearance_and_updates(ui);
        ui.add_space(8.0);
        self.jump_here(ui, "GitHub account");
        ui::card(ui, |ui| self.account_panel(ui));
        ui.add_space(8.0);
        self.folders_card(ui);
        ui.add_space(8.0);
        self.checks_cards(ui);
        ui.add_space(8.0);
        self.safety_card(ui);
        ui.add_space(8.0);
        self.privacy_card(ui);
        ui.add_space(8.0);
        self.help_card(ui);
        ui.add_space(8.0);
        self.about_card(ui);
        // Room below the last card, so any section can scroll to the top
        // when it's picked from the list (Help and About couldn't).
        // Only as much as the last card (About) needs to reach the top.
        let need = ui.clip_rect().height() - (ui.cursor().top() - self.about_top);
        ui.add_space(need.max(0.0));
    }

    fn folders_card(&mut self, ui: &mut egui::Ui) {
        self.jump_here(ui, "Folders & defaults");
        ui::card(ui, |ui| {
            ui::section_title(ui, "Folders & defaults");
            ui::setting(
                ui,
                "Workspace folder",
                "Where projects are unpacked and kept.",
                |ui| {
                    ui::named(
                        ui.add_sized(
                            [FIELD_W, 32.0],
                            egui::TextEdit::singleline(&mut self.config.workspace_dir)
                                .font(egui::TextStyle::Monospace),
                        ),
                        "Workspace folder",
                    );
                },
            );
            ui::setting_switch(
                ui,
                &mut self.config.watch_downloads,
                "Offer new zips from a folder",
                "A zip that finishes downloading there is offered at the top of Stage.",
            );
            if self.config.watch_downloads {
                ui::setting(
                    ui,
                    "Folder to watch",
                    "Empty: your Downloads folder.",
                    |ui| {
                        ui::named(
                            ui.add_sized(
                                [FIELD_W, 32.0],
                                egui::TextEdit::singleline(&mut self.config.watch_folder)
                                    .hint_text("~/Downloads"),
                            ),
                            "Folder to watch for new zips",
                        );
                    },
                );
            }
            ui::setting_switch(
                ui,
                &mut self.config.default_private,
                "New repos are private",
                "You can still change it for each push.",
            );
            ui::setting(
                ui,
                "Default license",
                "Added to new projects that have none.",
                |ui| {
                    let cb = egui::ComboBox::from_id_salt("deflic")
                        .width(FIELD_W - 8.0)
                        .selected_text(self.config.default_license.clone())
                        .show_ui(ui, |ui| {
                            for l in ["none", "MIT", "GPL-3.0"] {
                                ui.selectable_value(
                                    &mut self.config.default_license,
                                    l.to_string(),
                                    l,
                                );
                            }
                        });
                    ui::named(cb.response, "Default license");
                },
            );
            ui::setting(
                ui,
                "License holder",
                "The name in new license files.",
                |ui| {
                    ui::named(
                        ui.add_sized(
                            [FIELD_W, 32.0],
                            egui::TextEdit::singleline(&mut self.config.license_holder)
                                .hint_text("Your name"),
                        ),
                        "License holder",
                    );
                },
            );
            ui::setting_switch(
                ui,
                &mut self.config.archive_after_push,
                "Archive the zip after pushing",
                "Kept in the workspace's _archive folder.",
            );
            if self.config.archive_after_push {
                ui::setting(
                    ui,
                    "Archive by",
                    "Move takes the zip out of Downloads; Copy leaves it there.",
                    |ui| {
                        let sel = usize::from(self.config.archive_mode == "copy");
                        if let Some(i) = ui::segmented(ui, &["Move", "Copy"], sel, 160.0) {
                            self.config.archive_mode = ["move", "copy"][i].to_string();
                        }
                    },
                );
            }
            ui::setting(
                ui,
                "Tag prefix",
                "Put before the version in tags, as in v1.2.0.",
                |ui| {
                    ui::named(
                        ui.add_sized(
                            [FIELD_W, 32.0],
                            egui::TextEdit::singleline(&mut self.config.tag_prefix)
                                .font(egui::TextStyle::Monospace),
                        ),
                        "Tag prefix",
                    );
                },
            );
        });
    }

    /// Checks: the three recommended switches, then everything else under
    /// Advanced (folded, unless something there was changed).
    fn checks_cards(&mut self, ui: &mut egui::Ui) {
        self.jump_here(ui, "Checks");
        let bwrap = crate::sandbox::available();
        ui::card(ui, |ui| {
            ui::section_title(ui, "Checks before pushing");
            ui.add(
                egui::Label::new(ui::muted(
                    "What runs before anything is pushed. The recommended settings suit most projects.",
                ))
                .wrap(),
            );
            ui.add_space(6.0);
            ui::setting_switch(
                ui,
                &mut self.config.run_tests_before_push,
                "Run the project's tests before pushing",
                "Runs the jobs in .github/workflows here first. A failure blocks the push.",
            );
            // One switch for the four that make the checks behave like
            // GitHub's machine (each is under Advanced too).
            let c = &self.config;
            let like = c.match_github_checks
                && c.clean_test_home
                && c.github_fonts
                && (c.sandbox_checks || !bwrap);
            let mut on = like;
            ui::setting_switch(
                ui,
                &mut on,
                "Behave like GitHub's machine",
                "A sandbox, a fresh home folder and GitHub's fonts, so a pass here should pass there.",
            );
            if on != like {
                let c = &mut self.config;
                c.match_github_checks = on;
                c.clean_test_home = on;
                c.github_fonts = on;
                c.sandbox_checks = on && bwrap;
            }
            ui::setting_switch(
                ui,
                &mut self.config.block_on_secrets,
                "Block pushes with possible secrets",
                "Keys and passwords found in the project stop the push until you check them. You can mark a finding as not a secret.",
            );
            let d = crate::config::Config::default();
            let c = &self.config;
            let recommended = c.run_tests_before_push
                && like
                && c.block_on_secrets
                && !c.offline_checks
                && c.checks_at_once == d.checks_at_once
                && c.test_timeout_secs == d.test_timeout_secs;
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if recommended {
                    ui.label(
                        RichText::new(format!(
                            "{}  You're on the recommended settings.",
                            ui::icon::CHECK
                        ))
                        .color(ui::SUCCESS())
                        .size(ui::SMALL),
                    );
                } else {
                    ui.label(
                        ui::muted("Some checks differ from the recommended settings.")
                            .size(ui::SMALL),
                    );
                    if ui::small_btn(ui, "Use the recommended settings").clicked() {
                        let c = &mut self.config;
                        c.run_tests_before_push = true;
                        c.match_github_checks = true;
                        c.clean_test_home = true;
                        c.github_fonts = true;
                        c.sandbox_checks = bwrap;
                        c.offline_checks = false;
                        c.block_on_secrets = true;
                        c.checks_at_once = d.checks_at_once;
                        c.test_timeout_secs = d.test_timeout_secs;
                    }
                }
            });
        });
        ui.add_space(8.0);
        // Advanced: folded to one line until you open it.
        let open = self.checks_advanced;
        if ui::fold_row(
            ui,
            open,
            "Advanced",
            "How many at once, time limit, the pop-up, each GitHub-like setting, container jobs, exact mode",
        )
        .clicked()
        {
            self.checks_advanced = !open;
        }
        if !self.checks_advanced {
            return;
        }
        ui.add_space(6.0);
        ui::card(ui, |ui| {
            ui::section_title(ui, "Advanced");
            ui::setting(
                ui,
                "Projects checked at once",
                "Others wait their turn. Two suits a fast computer.",
                |ui| {
                    let sel = usize::from(self.config.checks_at_once >= 2);
                    if let Some(i) = ui::segmented(ui, &["One", "Two"], sel, 160.0) {
                        self.config.checks_at_once = if i == 1 { 2 } else { 1 };
                    }
                },
            );
            ui::setting(
                ui,
                "Test time limit",
                "A check that runs longer is stopped.",
                |ui| {
                    ui::number_field(
                        ui,
                        &mut self.config.test_timeout_secs,
                        30,
                        3600,
                        "seconds",
                        "Test time limit",
                    );
                },
            );
            ui::setting_switch(
                ui,
                &mut self.config.ready_popup,
                "Pop-up when ready to push",
                "Off: the list under Stage still shows it, and a desktop notification when StowLock isn't in front.",
            );
            ui.add_space(6.0);
            ui::section_title(ui, "Match GitHub, one by one");
            ui::setting_switch(
                ui,
                &mut self.config.match_github_checks,
                "Use the project's workflow steps",
                "Runs the same commands as its .github/workflows files.",
            );
            ui::setting_switch(
                ui,
                &mut self.config.clean_test_home,
                "Clean home folder",
                "Tests don't see your settings, app data or desktop session. Tool caches are kept.",
            );
            ui::setting_switch(
                ui,
                &mut self.config.github_fonts,
                "GitHub's fonts only",
                "DejaVu, Liberation and emoji, as on GitHub's machine.",
            );
            ui.add_enabled_ui(bwrap && self.config.clean_test_home, |ui| {
                ui::setting_switch(
                    ui,
                    &mut self.config.sandbox_checks,
                    "Sandbox",
                    if bwrap {
                        "Checks can't see your home folder, keys or running apps."
                    } else {
                        "Needs bubblewrap: sudo pacman -S bubblewrap (or Install missing tools in Health)."
                    },
                );
                ui.add_enabled_ui(self.config.sandbox_checks, |ui| {
                    ui.indent("offline", |ui| {
                        ui::setting_switch(
                            ui,
                            &mut self.config.offline_checks,
                            "Offline",
                            "No network, to find steps that quietly download.",
                        );
                    });
                });
            });
            let podman = proc::have("podman");
            let jobs_on = self.config.container_jobs;
            ui::setting_switch(
                ui,
                &mut self.config.container_jobs,
                "Container jobs",
                if !jobs_on || !podman {
                    "An Arch or Fedora job runs here in its own image, with podman."
                } else {
                    "The first time, the job's image is downloaded once (an Arch image is about 500 MB)."
                },
            );
            if self.config.container_jobs && !podman {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(
                            "podman isn't installed, so these jobs still run only on GitHub.",
                        )
                        .color(WARNING())
                        .size(ui::SMALL),
                    );
                    self.install_button(ui, &["podman".to_string()], false);
                });
            }
            let act_ready = proc::have("act") && proc::have("docker");
            if act_ready {
                ui::setting_switch(
                    ui,
                    &mut self.config.exact_github_checks,
                    "Exact mode",
                    "Runs the workflows exactly as GitHub would, with act.",
                );
            } else {
                ui::setting(
                    ui,
                    "Exact mode",
                    "Needs act and Docker: sudo pacman -S act docker. Not needed for container jobs.",
                    |ui| {
                        if ui::small_btn(ui, "Copy command").clicked() {
                            ui.ctx().copy_text("sudo pacman -S act docker".into());
                            self.toast("Copied.");
                        }
                        ui.add_enabled_ui(false, |ui| {
                            ui::switch_bare(ui, &mut self.config.exact_github_checks, "Exact mode");
                        });
                    },
                );
            }
        });
    }

    fn safety_card(&mut self, ui: &mut egui::Ui) {
        ui::card(ui, |ui| {
            ui::section_title(ui, "Space");
            if self.cache_size.is_none() {
                self.cache_size = Some(u64::MAX); // measuring
                let paths = self.paths.clone();
                self.spawn_bg(move || Msg::CacheSize(pipeline::cache_size(&paths)));
            }
            let help = match self.cache_size {
                Some(u64::MAX) | None => "Measuring…".to_string(),
                Some(n) => format!(
                    "{} of builds and tools kept to make checks fast. A project's cache goes after 30 days without a check.",
                    util::human_size(n)
                ),
            };
            let idle = self.busy.is_none();
            ui::setting(ui, "Check caches", &help, |ui| {
                if ui::button_enabled(ui, idle, ui::icon::TRASH, "Clear caches").clicked() {
                    let paths = self.paths.clone();
                    self.spawn_bg(move || Msg::CachesCleared(pipeline::clear_caches(&paths)));
                }
            });
        });
    }

    fn privacy_card(&mut self, ui: &mut egui::Ui) {
        self.jump_here(ui, "Privacy");
        ui::card(ui, |ui| {
            ui::section_title(ui, "Privacy");
            ui::setting(ui, "Delete logs and reports after", "", |ui| {
                ui::number_field(
                    ui,
                    &mut self.config.report_retention_days,
                    1,
                    365,
                    "days",
                    "Delete logs and reports after (days)",
                );
            });
            ui::setting(
                ui,
                "Clear saved attempts after",
                "0 keeps them until you clear them.",
                |ui| {
                    ui::number_field(
                        ui,
                        &mut self.config.attempt_days,
                        0,
                        365,
                        "days",
                        "Clear saved attempts after (days)",
                    );
                },
            );
            ui::setting(
                ui,
                "Logs and reports",
                "Removes every log and saved report now.",
                |ui| {
                    if ui::danger(ui, ui::icon::TRASH, "Clear logs and reports").clicked() {
                        match report::clear_logs_and_reports(&self.paths, &self.log) {
                            Ok(n) => self.toast(&format!("Removed {n} file(s).")),
                            Err(e) => self.fail(&e, "privacy"),
                        }
                    }
                },
            );
            ui::setting(ui, "Push history", "Empties the History screen.", |ui| {
                if ui::danger(ui, ui::icon::TRASH, "Clear push history").clicked() {
                    let _ = History::clear(&self.paths);
                    self.history = History::default();
                    self.toast("Push history cleared.");
                }
            });
            ui.add_space(4.0);
            egui::CollapsingHeader::new("What StowLock stores and sends").id_salt("privacy").show(ui, |ui| {
                ui.label("Sends to GitHub (through gh and git): the repos you choose to push, sign-in, your repo list.");
                ui.label(format!("Checks {} for new versions at most every 6 hours (no personal data sent).", self.config.update_repo));
                ui.label("Bug reports leave your computer only when you copy them or open an issue, after a preview.");
                ui.label("No tracking, analytics or automatic crash uploads.");
                ui.label(format!("Stores settings in {} and history, logs and reports in {} (only your account can read them).", util::tilde(&self.paths.config_dir), util::tilde(&self.paths.state_dir)));
            });
        });
    }

    fn about_card(&mut self, ui: &mut egui::Ui) {
        self.jump_here(ui, "About");
        self.about_top = ui.cursor().top();
        let mut do_install = false;
        ui::card(ui, |ui| {
            ui::section_title(ui, "About");
            if !self.really_installed {
                ui::setting(
                    ui,
                    "Install StowLock",
                    "Adds it to your app menu and keeps it up to date. It runs from here until then.",
                    |ui| {
                        do_install =
                            ui::button(ui, ui::icon::DOWNLOAD, "Install StowLock").clicked();
                    },
                );
            }
            let about = format!(
                "Free software under the GNU GPL v3 · github.com/{}",
                crate::config::UPDATE_REPO
            );
            ui::setting(ui, &format!("StowLock {APP_VERSION}"), &about, |ui| {
                if ui::danger(ui, "", "Uninstall StowLock…").clicked() {
                    self.show_uninstall = true;
                    self.uninstall.result = None;
                    self.uninstall.plan = None;
                    self.uninstall.typed.clear();
                }
            });
        });
        if do_install {
            self.install_self();
        }
    }

    pub(super) fn account_panel(&mut self, ui: &mut egui::Ui) {
        ui::section_title(ui, "GitHub account");
        if !self.env.checked {
            ui.horizontal_wrapped(|ui| {
                ui::spinner(ui);
                ui.label("Checking…");
            });
            return;
        }
        // 1. tools
        if !self.env.git || !self.env.gh {
            ui::banner(ui, WARNING(), |ui| {
                ui.label(format!(
                    "Missing: {}",
                    [
                        (!self.env.git).then_some("git"),
                        (!self.env.gh).then_some("GitHub's gh tool")
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" and ")
                ));
                ui.horizontal_wrapped(|ui| {
                    if self.tools_installing {
                        ui::spinner(ui);
                        ui.label("Installing… (enter your password in the dialog)");
                    } else if ui::button(ui, ui::icon::DOWNLOAD, "Install missing tools").clicked()
                    {
                        self.tools_installing = true;
                        self.spawn_bg(|| Msg::Tools(auth::install_tools()));
                    }
                });
                egui::CollapsingHeader::new(ui::muted("Show details"))
                    .id_salt("tooldetails")
                    .show(ui, |ui| {
                        ui.label(ui::mono("sudo pacman -S --needed git github-cli"));
                    });
            });
            if let Some(r) = &self.tools_result {
                ui.label(r);
            }
            return;
        }
        // 2. sign in
        if self.signin.active || self.signin.code.is_some() && self.env.login.is_none() {
            ui::banner(ui, ACCENT(), |ui| {
                if let Some(code) = &self.signin.code {
                    ui.label("Your one-time code (already copied):");
                    ui.label(
                        RichText::new(code)
                            .monospace()
                            .size(28.0)
                            .strong()
                            .color(ACCENT()),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Copy").clicked() {
                            ui.ctx().copy_text(code.clone());
                        }
                        if ui.button("Open GitHub").clicked() {
                            let _ = proc::xdg_open(auth::DEVICE_URL);
                        }
                    });
                    ui.label(
                        "Paste it on the GitHub page, then approve. This window updates by itself.",
                    );
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui::spinner(ui);
                        ui.label("Starting sign-in…");
                    });
                }
                if self.signin.active {
                    ui.horizontal_wrapped(|ui| {
                        ui::spinner(ui);
                        ui.label("Approve StowLock in your browser…");
                        if ui.button("Cancel").clicked() {
                            self.signin.cancel.store(true, Ordering::Relaxed);
                        }
                    });
                }
                if self.signin.code.is_none() && !self.signin.lines.is_empty() {
                    ui.label(ui::muted(format!(
                        "Couldn't read the code automatically. Open {} and follow gh's message:",
                        auth::DEVICE_URL
                    )));
                    ui.label(ui::mono(self.signin.lines.join("\n")).size(ui::SMALL));
                }
            });
        }
        if let Some(Err(e)) = &self.signin.result {
            ui.colored_label(WARNING(), e);
        }
        if self.env.accounts.is_empty() && self.env.login.is_none() {
            if !self.signin.active && ui::primary(ui, "Sign in with GitHub", true).clicked() {
                self.start_sign_in();
            }
        } else {
            let mut switch: Option<String> = None;
            let mut sign_out: Option<String> = None;
            for a in self.env.accounts.clone() {
                let help = match (a.active, a.secure) {
                    (true, true) => "Signed in. Pushes use this account.".to_string(),
                    (false, true) => "Signed in, not in use.".to_string(),
                    (_, false) => {
                        "Its token is in a plain file; move it to secure storage.".to_string()
                    }
                };
                ui::setting(ui, &a.login, &help, |ui| {
                    if !a.active && ui::button(ui, "", "Switch").clicked() {
                        switch = Some(a.login.clone());
                    }
                    if !a.secure
                        && ui::button(ui, ui::icon::SHIELD, "Move to secure storage").clicked()
                    {
                        self.start_sign_in();
                    }
                    if ui::button(ui, ui::icon::LOG_OUT, "Sign out").clicked() {
                        sign_out = Some(a.login.clone());
                    }
                });
            }
            if !self.env.orgs.is_empty() {
                ui.label(
                    ui::muted(format!("Organizations: {}", self.env.orgs.join(", ")))
                        .size(ui::SMALL),
                );
            }
            ui.horizontal_wrapped(|ui| {
                if !self.signin.active
                    && ui::button(ui, ui::icon::PLUS, "Add another account").clicked()
                {
                    self.start_sign_in();
                }
                if ui::button(ui, ui::icon::REFRESH, "Refresh").clicked() {
                    self.refresh_env();
                }
            });
            if let Some(l) = switch {
                let o = auth::switch_account(&l);
                self.log.command("auth", &o);
                self.refresh_env();
            }
            if let Some(l) = sign_out {
                let o = auth::sign_out(&l);
                self.log.command("auth", &o);
                self.refresh_env();
            }
        }
        // 3. identity
        ui.add_space(8.0);
        ui::setting(
            ui,
            "Name for commits",
            "Shown as the author of each commit.",
            |ui| {
                ui::named(
                    ui.add_sized(
                        [FIELD_W, 32.0],
                        egui::TextEdit::singleline(&mut self.identity_name),
                    ),
                    "Name for commits",
                );
            },
        );
        ui::setting(
            ui,
            "Email for commits",
            "Your private GitHub email keeps yours hidden.",
            |ui| {
                ui::named(
                    ui.add_sized(
                        [FIELD_W, 32.0],
                        egui::TextEdit::singleline(&mut self.identity_email),
                    ),
                    "Email for commits",
                );
            },
        );
        ui.horizontal_wrapped(|ui| {
            if ui::button(ui, ui::icon::EYE_OFF, "Use my private GitHub email").clicked() {
                if let Some(e) = auth::noreply_email() {
                    self.identity_email = e;
                } else {
                    self.toast("Sign in to GitHub first.");
                }
            }
            let changed = Some(self.identity_name.clone()) != self.env.name
                || Some(self.identity_email.clone()) != self.env.email;
            if ui
                .add_enabled(
                    changed
                        && !self.identity_name.trim().is_empty()
                        && self.identity_email.contains('@'),
                    egui::Button::new(format!("{}  Save", ui::icon::SAVE)),
                )
                .clicked()
            {
                match git::set_global_identity(
                    self.identity_name.trim(),
                    self.identity_email.trim(),
                ) {
                    Ok(_) => {
                        self.toast("Saved.");
                        self.refresh_env();
                    }
                    Err(e) => self.fail(&e, "settings"),
                }
            }
        });
    }

    pub(super) fn confirm_issue_banner(&mut self, ui: &mut egui::Ui) {
        let who = self
            .env
            .login
            .clone()
            .unwrap_or_else(|| "your account".into());
        let repo = self.config.update_repo.clone();
        // Public or private? Asked once, when the banner first shows.
        if self.bug.issue_private.is_none() {
            let o = proc::run(
                "gh",
                &[
                    "repo",
                    "view",
                    &repo,
                    "--json",
                    "visibility",
                    "-q",
                    ".visibility",
                ],
                &proc::Opts::default_timeout().with_timeout(10),
            );
            self.bug.issue_private =
                Some(o.ok() && o.stdout_trim().eq_ignore_ascii_case("private"));
        }
        let private = self.bug.issue_private == Some(true);
        ui::banner(ui, WARNING(), |ui| {
            ui.add(
                egui::Label::new(if private {
                    format!("This creates an issue on {repo}, a private repo: only the owner can see it. It's opened under the account {who}.")
                } else {
                    format!("This creates a PUBLIC issue on {repo}: anyone can read it. It's opened under the account {who}.")
                })
                .wrap(),
            );
            ui.add(
                egui::Label::new(ui::muted("GitHub's form is filled in with the summary and system details only. The full report is saved as a file for you to attach.").size(ui::SMALL))
                    .wrap(),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button("Open the issue form").clicked() {
                    match report::save_report(&self.paths, "bugreport", &self.bug.preview) {
                        Ok(p) => {
                            let name = p
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            let body = report::issue_body(&self.bug.preview, &name);
                            let url = report::new_issue_url(&repo, "Bug report", &body);
                            let _ = proc::xdg_open(&url);
                            // Show the file so it can be dragged into the form.
                            if let Some(dir) = p.parent() {
                                let _ = proc::xdg_open(&dir.display().to_string());
                            }
                            self.toast(&format!(
                                "Attach {name} to the issue (its folder is open)."
                            ));
                        }
                        Err(e) => self.fail(&e, "report"),
                    }
                    self.bug.confirm_issue = false;
                }
                if ui.button("Cancel").clicked() {
                    self.bug.confirm_issue = false;
                }
            });
        });
    }

    pub(super) fn uninstall_window(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut do_exec = false;
        let mut quit = false;
        ui_window(ctx, "Uninstall StowLock", 580.0)
            .open(&mut open)
            .show(ctx, |ui| {
                if let Some(res) = &self.uninstall.result {
                    match res {
                        Ok(out) => {
                            ui.label(
                                RichText::new("StowLock was uninstalled.")
                                    .strong()
                                    .color(SUCCESS()),
                            );
                            for r in &out.removed {
                                ui.label(ui::mono(format!("removed {r}")).size(ui::SMALL));
                            }
                            for t in &out.trashed {
                                ui.label(ui::mono(format!("moved to Trash: {t}")).size(ui::SMALL));
                            }
                            for p in &out.problems {
                                ui.colored_label(WARNING(), p);
                            }
                            if !out.trashed.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label("The Trash still holds those files.");
                                    if ui.link("Empty Trash").clicked() {
                                        let _ = proc::xdg_open("trash:/");
                                    }
                                });
                            }
                            if ui.button("Close StowLock").clicked() {
                                quit = true;
                            }
                        }
                        Err(e) => {
                            ui.colored_label(ERROR(), e);
                        }
                    }
                    return;
                }
                let before = self.uninstall.level;
                ui.radio_value(
                    &mut self.uninstall.level,
                    UninstallLevel::AppOnly,
                    "App only: the program, launcher entry, icon and cache",
                );
                ui.radio_value(
                    &mut self.uninstall.level,
                    UninstallLevel::AppAndData,
                    "App and data: also settings, push history, logs and reports",
                );
                ui.radio_value(
                    &mut self.uninstall.level,
                    UninstallLevel::Everything,
                    RichText::new("Everything: also your projects folder and archived zips")
                        .color(ERROR()),
                );
                if before != self.uninstall.level || self.uninstall.plan.is_none() {
                    self.uninstall.plan = Some(uninstall::plan(
                        self.uninstall.level,
                        &self.paths,
                        &self.config,
                        &self.install_inst,
                        &util::home_dir(),
                    ));
                    self.uninstall.typed.clear();
                }
                let plan = self.uninstall.plan.clone().unwrap();
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .id_salt("uplan")
                    .show(ui, |ui| {
                        ui.label(ui::mono(plan.describe()).size(ui::SMALL));
                    });
                let mut allowed = true;
                if plan.level == UninstallLevel::Everything {
                    if !plan.refused.is_empty() {
                        allowed = false;
                    } else {
                        if !plan.unpushed.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(
                                    WARNING(),
                                    "Some projects have work that isn't on GitHub.",
                                );
                                if ui.button("Open Folder").clicked() {
                                    let _ = proc::xdg_open(&plan.workspace.display().to_string());
                                }
                            });
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Type DELETE to confirm:");
                            ui::named(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.uninstall.typed)
                                        .desired_width(100.0)
                                        .font(egui::TextStyle::Monospace),
                                ),
                                "Type DELETE to confirm",
                            );
                        });
                        ui::tick(
                            ui,
                            &mut self.uninstall.permanent,
                            "Delete permanently instead of moving to the Trash",
                        );
                        allowed = self.uninstall.typed.trim() == "DELETE";
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            allowed,
                            egui::Button::new(
                                RichText::new(format!("Uninstall ({})", plan.level.label()))
                                    .color(ERROR())
                                    .strong(),
                            ),
                        )
                        .clicked()
                    {
                        do_exec = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_uninstall = false;
                    }
                });
            });
        if do_exec {
            if let Some(plan) = &self.uninstall.plan {
                let confirmed = self.uninstall.typed.trim() == "DELETE";
                let r = uninstall::execute(plan, confirmed, self.uninstall.permanent);
                if let Ok(out) = &r {
                    if out.problems.is_empty() {
                        HealthState::record(&self.paths, "Uninstall", true, "");
                    }
                }
                self.uninstall.result = Some(r);
            }
        }
        if quit {
            report::mark_stopped(&self.paths);
            std::process::exit(0);
        }
        if !open {
            self.show_uninstall = false;
        }
    }
}
