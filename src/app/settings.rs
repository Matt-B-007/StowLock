// SPDX-License-Identifier: GPL-3.0-or-later
//! The Settings screen: its sections, the account panel and uninstalling.
use super::*;

/// The Settings sections, in the order they're on the page.
pub(super) const SETTINGS_SECTIONS: [&str; 9] = [
    "Updates",
    "Appearance",
    "GitHub account",
    "Folders & defaults",
    "Checks",
    "Notifications",
    "Privacy",
    "Help",
    "About",
];

/// Text boxes in Settings are all this wide, so they line up.
const FIELD_W: i32 = 300;

impl App {
    /// A place on the page a section's name scrolls to.
    pub(super) fn jump_here(&mut self, d: &mut Doc, name: &'static str) {
        d.anchor(name);
    }

    /// The Settings sections down the left, beside the page (in a wide
    /// window).
    pub(super) fn settings_nav(&mut self, d: &mut Doc) {
        d.title("Settings", "Saved as you change them");
        d.space(10.0);
        for s in SETTINGS_SECTIONS {
            let on = self.settings_picked == Some(s);
            if d.nav("", s, on, |_| {}) {
                self.settings_jump = Some(s);
                self.settings_picked = Some(s);
            }
        }
    }

    /// Help: shortcuts, the tour, bug reports, what's new (what the Help menu had).
    fn help_card(&mut self, d: &mut Doc) {
        self.jump_here(d, "Help");
        let mut cmd = None;
        let mut find = false;
        let mut news = false;
        d.card(|d| {
            d.heading("Help");
            d.row(|r| {
                find = r.button_icon(ui::icon::SEARCH, "Find a command  Ctrl+K");
                if r.button_icon(ui::icon::KEYBOARD, "Keyboard shortcuts  F1") {
                    cmd = Some(help::Cmd::Shortcuts);
                }
                if r.button_icon(ui::icon::PLAY, "Take the tour") {
                    cmd = Some(help::Cmd::Tour);
                }
            });
            d.row(|r| {
                if r.button_icon(ui::icon::BUG, "Write a bug report") {
                    cmd = Some(help::Cmd::Go(Tab::Report));
                }
                news = r.button_icon(ui::icon::EXTERNAL, "What's new");
                if r.button_icon(ui::icon::ACTIVITY, "Health and self-test") {
                    cmd = Some(help::Cmd::Go(Tab::Health));
                }
            });
        });
        if find {
            self.palette = Some(help::Palette::default());
        }
        if news {
            let _ = proc::xdg_open(&format!(
                "https://github.com/{}/releases",
                crate::config::UPDATE_REPO
            ));
        }
        if let Some(c) = cmd {
            self.run_cmd(c);
        }
    }

    pub(super) fn settings_screen(&mut self, d: &mut Doc) {
        // In a narrow window the sections are a row of links at the top;
        // otherwise they're down the left (drawn by the window).
        if !self.settings_side {
            d.title("Settings", "Saved as you change them");
            d.space(6.0);
            if let Some(s) = d.links(&SETTINGS_SECTIONS) {
                self.settings_jump = Some(s);
                self.settings_picked = Some(s);
            }
            d.space(8.0);
        }
        self.appearance_and_updates(d);
        d.space(8.0);
        self.jump_here(d, "GitHub account");
        d.card(|d| self.account_panel(d));
        d.space(8.0);
        self.folders_card(d);
        d.space(8.0);
        self.checks_cards(d);
        d.space(8.0);
        self.safety_card(d);
        d.space(8.0);
        self.notifications_card(d);
        d.space(8.0);
        self.privacy_card(d);
        d.space(8.0);
        self.help_card(d);
        d.space(8.0);
        self.about_card(d);
        // Room below the last card, so any section can scroll to the top
        // when it's picked from the list (Help and About couldn't).
        d.space(self.input.window_height.max(600.0) - 120.0);
    }

    fn notifications_card(&mut self, d: &mut Doc) {
        self.jump_here(d, "Notifications");
        let c = &mut self.config;
        d.card(|d| {
            d.heading("Notifications");
            d.setting_switch(
                &mut c.desktop_notifications,
                "Desktop notifications",
                "When checks, a push or GitHub's build finish while StowLock isn't in front.",
            );
            d.setting_switch(
                &mut c.ready_popup,
                "Pop-up when ready to push",
                "For a project you're not looking at. Off: Projects still shows it.",
            );
        });
    }

    fn folders_card(&mut self, d: &mut Doc) {
        self.jump_here(d, "Folders & defaults");
        let c = &mut self.config;
        d.card(|d| {
            d.heading("Folders & defaults");
            d.setting(
                "Workspace folder",
                "Where projects are unpacked and kept.",
                |r| {
                    r.input_width(
                        "Workspace folder",
                        &mut c.workspace_dir,
                        "~/GitHub_Projects",
                        FIELD_W,
                    );
                },
            );
            d.setting_switch(
                &mut c.watch_downloads,
                "Offer new zips from a folder",
                "A zip that finishes downloading there is offered at the top of Projects.",
            );
            if c.watch_downloads {
                d.setting("Folder to watch", "Empty: your Downloads folder.", |r| {
                    r.input_width(
                        "Folder to watch for new zips",
                        &mut c.watch_folder,
                        "~/Downloads",
                        FIELD_W,
                    );
                });
            }
            d.setting_switch(
                &mut c.default_private,
                "New repos are private",
                "You can still change it for each push.",
            );
            let licences = ["none", "MIT", "GPL-3.0"];
            let shown: Vec<String> = licences.iter().map(|s| s.to_string()).collect();
            let mut sel = licences
                .iter()
                .position(|l| *l == c.default_license)
                .unwrap_or(0);
            d.setting(
                "Default license",
                "Added to new projects that have none.",
                |r| {
                    if r.combo("Default license", &shown, &mut sel) {
                        c.default_license = licences[sel].to_string();
                    }
                },
            );
            d.setting("License holder", "The name in new license files.", |r| {
                r.input_width(
                    "License holder",
                    &mut c.license_holder,
                    "Your name",
                    FIELD_W,
                );
            });
            d.setting_switch(
                &mut c.archive_after_push,
                "Archive the zip after pushing",
                "Kept in the workspace's _archive folder.",
            );
            if c.archive_after_push {
                let mut sel = usize::from(c.archive_mode == "copy");
                d.setting(
                    "Archive by",
                    "Move takes the zip out of Downloads; Copy leaves it there.",
                    |r| {
                        if r.segmented("Archive by", &["Move", "Copy"], &mut sel) {
                            c.archive_mode = ["move", "copy"][sel].to_string();
                        }
                    },
                );
            }
            d.setting(
                "Tag prefix",
                "Put before the version in tags, as in v1.2.0.",
                |r| {
                    r.input_width("Tag prefix", &mut c.tag_prefix, "v", FIELD_W);
                },
            );
        });
    }

    /// Checks: the three recommended switches, then everything else under
    /// Advanced (folded, unless something there was changed).
    fn checks_cards(&mut self, d: &mut Doc) {
        self.jump_here(d, "Checks");
        let bwrap = crate::sandbox::available();
        let mut use_recommended = false;
        {
            let c = &mut self.config;
            d.card(|d| {
                d.heading("Checks before pushing");
                d.text(muted("What runs before anything is pushed. The recommended settings suit most projects."));
                d.space(6.0);
                d.setting_switch(
                    &mut c.run_tests_before_push,
                    "Run the project's tests before pushing",
                    "Runs the jobs in .github/workflows here first. A failure blocks the push.",
                );
                // One switch for the four that make the checks behave like
                // GitHub's machine (each is under Advanced too).
                let like = c.match_github_checks
                    && c.clean_test_home
                    && c.github_fonts
                    && (c.sandbox_checks || !bwrap);
                let mut on = like;
                d.setting_switch(
                    &mut on,
                    "Behave like GitHub's machine",
                    "A sandbox, a fresh home folder and GitHub's fonts, so a pass here should pass there.",
                );
                if on != like {
                    c.match_github_checks = on;
                    c.clean_test_home = on;
                    c.github_fonts = on;
                    c.sandbox_checks = on && bwrap;
                }
                d.setting_switch(
                    &mut c.auto_check,
                    "Start the checks when a zip is added",
                    "Unpacks and checks it straight away, with no Stage & check click (off: you can change the details first). Nothing goes to GitHub until you push.",
                );
                d.setting_switch(
                    &mut c.block_on_secrets,
                    "Block pushes with possible secrets",
                    "Keys and passwords found in the project stop the push until you check them. You can mark a finding as not a secret.",
                );
                let def = crate::config::Config::default();
                let like = c.match_github_checks && c.clean_test_home && c.github_fonts && (c.sandbox_checks || !bwrap);
                let recommended = c.run_tests_before_push
                    && like
                    && c.block_on_secrets
                    && !c.offline_checks
                    && c.checks_at_once == def.checks_at_once
                    && c.test_timeout_secs == def.test_timeout_secs;
                d.space(4.0);
                d.row(|r| {
                    if recommended {
                        r.icon(ui::icon::CHECK, doc::SUCCESS);
                        r.text(t("You're on the recommended settings.").tone(doc::SUCCESS).small());
                    } else {
                        r.text(muted("Some checks differ from the recommended settings.").small());
                        use_recommended = r.small("Use the recommended settings");
                    }
                    r.fill();
                });
            });
        }
        if use_recommended {
            let d0 = crate::config::Config::default();
            let c = &mut self.config;
            c.run_tests_before_push = true;
            c.match_github_checks = true;
            c.clean_test_home = true;
            c.github_fonts = true;
            c.sandbox_checks = bwrap;
            c.offline_checks = false;
            c.block_on_secrets = true;
            c.checks_at_once = d0.checks_at_once;
            c.test_timeout_secs = d0.test_timeout_secs;
        }
        d.space(8.0);
        // Advanced: folded to one line until you open it.
        let open = self.checks_advanced;
        if d.fold(
            "Advanced",
            "How many at once, time limit, each GitHub-like setting, container jobs, exact mode",
            open,
        ) {
            self.checks_advanced = !open;
        }
        if !self.checks_advanced {
            return;
        }
        d.space(6.0);
        let podman = proc::have("podman");
        let act_ready = proc::have("act") && proc::have("docker");
        let mut copy_act = false;
        let mut want_podman = false;
        {
            let c = &mut self.config;
            d.card(|d| {
                d.heading("Advanced");
                let mut sel = match c.checks_at_once {
                    0 => 2,
                    1 => 0,
                    _ => 1,
                };
                let auto = super::slots::auto_checks_at_once();
                let help = if c.checks_at_once == 0 {
                    format!(
                        "Others wait their turn. Automatic: {auto} on this computer, from its cores and free memory (up to four)."
                    )
                } else {
                    "Others wait their turn. Two suits a fast computer; Automatic picks from its cores and free memory.".to_string()
                };
                d.setting("Projects checked at once", &help, |r| {
                    if r.segmented("Projects checked at once", &["One", "Two", "Automatic"], &mut sel) {
                        c.checks_at_once = match sel {
                            0 => 1,
                            1 => 2,
                            _ => 0,
                        };
                    }
                });
                d.setting("Test time limit", "A step that runs longer is stopped (seconds), unless its workflow sets its own (timeout-minutes). GitHub allows six hours.", |r| {
                    r.number("Test time limit", &mut c.test_timeout_secs, 30, 6 * 3600);
                    r.muted("seconds");
                });
                d.space(6.0);
                d.heading("Match GitHub, one by one");
                d.setting_switch(
                    &mut c.match_github_checks,
                    "Use the project's workflow steps",
                    "Runs the same commands as its .github/workflows files.",
                );
                d.setting_switch(
                    &mut c.clean_test_home,
                    "Clean home folder",
                    "Tests don't see your settings, app data or desktop session. Tool caches are kept.",
                );
                d.setting_switch(
                    &mut c.github_fonts,
                    "GitHub's fonts only",
                    "DejaVu, Liberation and emoji, as on GitHub's machine.",
                );
                let can_sandbox = bwrap && c.clean_test_home;
                d.setting(
                    "Sandbox",
                    if bwrap {
                        "Checks can't see your home folder, keys or running apps."
                    } else {
                        "Needs bubblewrap: sudo pacman -S bubblewrap (or Install missing tools in Health)."
                    },
                    |r| {
                        r.switch_enabled(&mut c.sandbox_checks, "", can_sandbox);
                    },
                );
                let can_offline = can_sandbox && c.sandbox_checks;
                d.setting("Offline", "No network, to find steps that quietly download.", |r| {
                    r.switch_enabled(&mut c.offline_checks, "", can_offline);
                });
                let jobs_on = c.container_jobs;
                d.setting_switch(
                    &mut c.container_jobs,
                    "Container jobs",
                    if !jobs_on || !podman {
                        "An Arch or Fedora job runs here in its own image, with podman."
                    } else {
                        "The first time, the job's image is downloaded once (an Arch image is about 500 MB)."
                    },
                );
                if c.container_jobs && !podman {
                    d.text(t("podman isn't installed, so these jobs still run only on GitHub.").tone(doc::WARNING).small());
                    want_podman = true;
                }
                if act_ready {
                    d.setting_switch(
                        &mut c.exact_github_checks,
                        "Exact mode",
                        "Runs the workflows exactly as GitHub would, with act.",
                    );
                } else {
                    d.setting(
                        "Exact mode",
                        "Needs act and Docker: sudo pacman -S act docker. Not needed for container jobs.",
                        |r| {
                            copy_act = r.small("Copy command");
                            r.switch_enabled(&mut c.exact_github_checks, "", false);
                        },
                    );
                }
            });
        }
        if want_podman {
            self.install_button(d, &["podman".to_string()], false);
        }
        if copy_act {
            self.copy("sudo pacman -S act docker");
            self.toast("Copied.");
        }
    }

    fn safety_card(&mut self, d: &mut Doc) {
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
        let mut clear = false;
        d.card(|d| {
            d.heading("Space");
            d.setting("Check caches", &help, |r| {
                clear = r.button_enabled(idle, ui::icon::TRASH, "Clear caches");
            });
        });
        if clear {
            let paths = self.paths.clone();
            self.spawn_bg(move || Msg::CachesCleared(pipeline::clear_caches(&paths)));
        }
    }

    fn privacy_card(&mut self, d: &mut Doc) {
        self.jump_here(d, "Privacy");
        let (mut clear_logs, mut clear_history) = (false, false);
        let open = self.folds.contains("privacy-details");
        let mut toggle = false;
        let repo = self.config.update_repo.clone();
        let (cfg_dir, state_dir) = (
            util::tilde(&self.paths.config_dir),
            util::tilde(&self.paths.state_dir),
        );
        let c = &mut self.config;
        d.card(|d| {
            d.heading("Privacy");
            d.setting("Delete logs and reports after", "Days.", |r| {
                r.number("Delete logs and reports after (days)", &mut c.report_retention_days, 1, 365);
            });
            d.setting("Clear saved attempts after", "Days; 0 keeps them until you clear them.", |r| {
                r.number("Clear saved attempts after (days)", &mut c.attempt_days, 0, 365);
            });
            d.setting("Logs and reports", "Removes every log and saved report now.", |r| {
                clear_logs = r.danger(ui::icon::TRASH, "Clear logs and reports");
            });
            d.setting("Push history", "Empties All releases, and each project's tries.", |r| {
                clear_history = r.danger(ui::icon::TRASH, "Clear push history");
            });
            d.space(4.0);
            toggle = d.fold("What StowLock stores and sends", "", open);
            if open {
                d.text("Sends to GitHub (through gh and git): the repos you choose to push, sign-in, your repo list.");
                d.text(format!("Checks {repo} for new versions at most every 6 hours (no personal data sent)."));
                d.text("Bug reports leave your computer only when you copy them or open an issue, after a preview.");
                d.text("No tracking, analytics or automatic crash uploads.");
                d.text(format!("Stores settings in {cfg_dir} and history, logs and reports in {state_dir} (only your account can read them)."));
            }
        });
        if toggle {
            if open {
                self.folds.remove("privacy-details");
            } else {
                self.folds.insert("privacy-details");
            }
        }
        if clear_logs {
            match report::clear_logs_and_reports(&self.paths, &self.log) {
                Ok(n) => self.toast(&format!("Removed {n} file(s).")),
                Err(e) => self.fail(&e, "privacy"),
            }
        }
        if clear_history {
            let _ = History::clear(&self.paths);
            self.history = History::default();
            let _ = self.tries.clear(&self.paths);
            self.toast("Push history cleared.");
        }
    }

    fn about_card(&mut self, d: &mut Doc) {
        self.jump_here(d, "About");
        let (mut do_install, mut uninstall) = (false, false);
        let installed = self.really_installed;
        d.card(|d| {
            d.heading("About");
            if !installed {
                d.setting(
                    "Install StowLock",
                    "Adds it to your app menu and keeps it up to date. It runs from here until then.",
                    |r| do_install = r.button_icon(ui::icon::DOWNLOAD, "Install StowLock"),
                );
            }
            let about = format!(
                "Free software under the GNU GPL v3 · github.com/{}",
                crate::config::UPDATE_REPO
            );
            d.setting(&format!("StowLock {APP_VERSION}"), &about, |r| {
                uninstall = r.add(B::danger("Uninstall StowLock…"));
            });
        });
        if uninstall {
            self.show_uninstall = true;
            self.uninstall.result = None;
            self.uninstall.plan = None;
            self.uninstall.typed.clear();
        }
        if do_install {
            self.install_self();
        }
    }

    pub(super) fn account_panel(&mut self, d: &mut Doc) {
        d.heading("GitHub account");
        if !self.env.checked {
            d.row(|r| {
                r.spinner();
                r.text("Checking…");
            });
            return;
        }
        if !self.tools_step(d) {
            return;
        }
        self.sign_in_step(d);
        if self.env.accounts.is_empty() && self.env.login.is_none() {
            let mut go = false;
            if !self.signin.active {
                d.row(|r| go = r.primary("Sign in with GitHub", true));
            }
            if go {
                self.start_sign_in();
            }
        } else {
            let mut switch: Option<String> = None;
            let mut sign_out: Option<String> = None;
            let mut secure = false;
            for a in self.env.accounts.clone() {
                let help = match (a.active, a.secure) {
                    (true, true) => "Signed in. Pushes use this account.".to_string(),
                    (false, true) => "Signed in, not in use.".to_string(),
                    (_, false) => {
                        "Its token is in a plain file; move it to secure storage.".to_string()
                    }
                };
                d.setting(&a.login, &help, |r| {
                    if !a.active
                        && r.add(B::button("Switch").name(format!("Switch to {}", a.login)))
                    {
                        switch = Some(a.login.clone());
                    }
                    if !a.secure && r.button_icon(ui::icon::SHIELD, "Move to secure storage") {
                        secure = true;
                    }
                    if r.add(
                        B::button("Sign out")
                            .icon(ui::icon::LOG_OUT)
                            .name(format!("Sign out {}", a.login)),
                    ) {
                        sign_out = Some(a.login.clone());
                    }
                });
            }
            if !self.env.orgs.is_empty() {
                d.text(muted(format!("Organizations: {}", self.env.orgs.join(", "))).small());
            }
            let (mut add, mut refresh) = (false, false);
            let active = self.signin.active;
            d.row(|r| {
                if !active {
                    add = r.button_icon(ui::icon::PLUS, "Add another account");
                }
                refresh = r.button_icon(ui::icon::REFRESH, "Refresh");
            });
            if secure || add {
                self.start_sign_in();
            }
            if refresh {
                self.refresh_env();
            }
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
        d.space(8.0);
        let (name, email) = (&mut self.identity_name, &mut self.identity_email);
        d.setting(
            "Name for commits",
            "Shown as the author of each commit.",
            |r| {
                r.input_width("Name for commits", name, "Your name", FIELD_W);
            },
        );
        d.setting(
            "Email for commits",
            "Your private GitHub email keeps yours hidden.",
            |r| {
                r.input_width("Email for commits", email, "you@example.com", FIELD_W);
            },
        );
        let changed = Some(self.identity_name.clone()) != self.env.name
            || Some(self.identity_email.clone()) != self.env.email;
        let can_save =
            changed && !self.identity_name.trim().is_empty() && self.identity_email.contains('@');
        let (mut private, mut save) = (false, false);
        d.row(|r| {
            private = r.button_icon(ui::icon::EYE_OFF, "Use my private GitHub email");
            save = r.add(B::button("Save").icon(ui::icon::SAVE).enabled(can_save));
        });
        if private {
            if let Some(e) = auth::noreply_email() {
                self.identity_email = e;
            } else {
                self.toast("Sign in to GitHub first.");
            }
        }
        if save {
            match git::set_global_identity(self.identity_name.trim(), self.identity_email.trim()) {
                Ok(_) => {
                    self.toast("Saved.");
                    self.refresh_env();
                }
                Err(e) => self.fail(&e, "settings"),
            }
        }
    }

    /// Step 1: git and gh, with a button to install what's missing. True
    /// once they're there.
    pub(super) fn tools_step(&mut self, d: &mut Doc) -> bool {
        if !self.env.git || !self.env.gh {
            let missing = [
                (!self.env.git).then_some("git"),
                (!self.env.gh).then_some("GitHub's gh tool"),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" and ");
            let installing = self.tools_installing;
            let mut go = false;
            let open = self.folds.contains("tool-details");
            let mut toggle = false;
            d.banner(doc::WARNING, |d| {
                d.text(format!("Missing: {missing}"));
                d.row(|r| {
                    if installing {
                        r.spinner();
                        r.text("Installing… (enter your password in the dialog)");
                    } else {
                        go = r.add(B::primary("Install missing tools").icon(ui::icon::DOWNLOAD));
                    }
                });
                toggle = d.fold("Show details", "", open);
                if open {
                    d.code("sudo pacman -S --needed git github-cli", "Install command");
                }
            });
            if toggle {
                if open {
                    self.folds.remove("tool-details");
                } else {
                    self.folds.insert("tool-details");
                }
            }
            if go {
                self.tools_installing = true;
                self.spawn_bg(|| Msg::Tools(auth::install_tools()));
            }
            if let Some(r) = &self.tools_result {
                d.text(r.as_str());
            }
            return false;
        }
        true
    }

    /// Step 2: the one-time code while signing in, and what went wrong.
    pub(super) fn sign_in_step(&mut self, d: &mut Doc) {
        if self.signin.active || self.signin.code.is_some() && self.env.login.is_none() {
            let code = self.signin.code.clone();
            let active = self.signin.active;
            let lines = self.signin.lines.clone();
            let (mut copy, mut open, mut cancel) = (false, false, false);
            d.banner(doc::ACCENT, |d| {
                if let Some(code) = &code {
                    d.text("Your one-time code (already copied):");
                    d.text(t(code).mono().display().tone(doc::ACCENT));
                    d.row(|r| {
                        copy = r.button("Copy");
                        open = r.button("Open GitHub");
                    });
                    d.text(
                        "Paste it on the GitHub page, then approve. This window updates by itself.",
                    );
                } else {
                    d.row(|r| {
                        r.spinner();
                        r.text("Starting sign-in…");
                    });
                }
                if active {
                    d.row(|r| {
                        r.spinner();
                        r.text("Approve StowLock in your browser…");
                        cancel = r.button("Cancel");
                    });
                }
                if code.is_none() && !lines.is_empty() {
                    d.text(muted(format!(
                        "Couldn't read the code automatically. Open {} and follow gh's message:",
                        auth::DEVICE_URL
                    )));
                    d.code(&lines.join("\n"), "gh's message");
                }
            });
            if copy {
                if let Some(c) = &code {
                    self.copy(c);
                }
            }
            if open {
                let _ = proc::xdg_open(auth::DEVICE_URL);
            }
            if cancel {
                self.signin.cancel.store(true, Ordering::Relaxed);
            }
        }
        if let Some(Err(e)) = &self.signin.result {
            d.text(t(e).tone(doc::WARNING));
        }
    }

    pub(super) fn confirm_issue_banner(&mut self, d: &mut Doc) {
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
        let (mut open, mut cancel) = (false, false);
        d.banner(doc::WARNING, |d| {
            d.text(if private {
                format!("This creates an issue on {repo}, a private repo: only the owner can see it. It's opened under the account {who}.")
            } else {
                format!("This creates a PUBLIC issue on {repo}: anyone can read it. It's opened under the account {who}.")
            });
            d.text(muted("GitHub's form is filled in with the summary and system details only. The full report is saved as a file for you to attach.").small());
            d.row(|r| {
                open = r.button("Open the issue form");
                cancel = r.button("Cancel");
            });
        });
        if open {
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
                    self.toast(&format!("Attach {name} to the issue (its folder is open)."));
                }
                Err(e) => self.fail(&e, "report"),
            }
            self.bug.confirm_issue = false;
        }
        if cancel {
            self.bug.confirm_issue = false;
        }
    }

    pub(super) fn uninstall_window(&mut self, m: &mut Pop) {
        if !m.claim("Uninstall StowLock", 600.0, "uninstall") {
            return;
        }
        let closed = m.closed("uninstall");
        let (mut do_exec, mut quit, mut cancel, mut trash, mut open_ws) =
            (false, false, false, false, false);
        let d = &mut m.d;
        if let Some(res) = &self.uninstall.result {
            match res {
                Ok(out) => {
                    d.text(t("StowLock was uninstalled.").strong().tone(doc::SUCCESS));
                    let mut lines: Vec<String> =
                        out.removed.iter().map(|r| format!("removed {r}")).collect();
                    lines.extend(out.trashed.iter().map(|t| format!("moved to Trash: {t}")));
                    if !lines.is_empty() {
                        d.code(&lines.join("\n"), "What was removed");
                    }
                    for p in &out.problems {
                        d.text(t(p).tone(doc::WARNING));
                    }
                    if !out.trashed.is_empty() {
                        d.row(|r| {
                            r.text("The Trash still holds those files.");
                            trash = r.link("Empty Trash");
                        });
                    }
                    d.row(|r| quit = r.button("Close StowLock"));
                }
                Err(e) => d.text(t(e).tone(doc::ERROR)),
            }
        } else {
            let before = self.uninstall.level;
            let u = &mut self.uninstall;
            for (level, words, tone) in [
                (
                    UninstallLevel::AppOnly,
                    "App only: the program, launcher entry, icon and cache",
                    doc::NORMAL,
                ),
                (
                    UninstallLevel::AppAndData,
                    "App and data: also settings, push history, logs and reports",
                    doc::NORMAL,
                ),
                (
                    UninstallLevel::Everything,
                    "Everything: also your projects folder and archived zips",
                    doc::ERROR,
                ),
            ] {
                d.row(|r| {
                    if r.radio(u.level == level, words) {
                        u.level = level;
                    }
                    if tone == doc::ERROR {
                        r.icon(ui::icon::TRIANGLE_ALERT, doc::ERROR);
                    }
                });
            }
            if before != u.level || u.plan.is_none() {
                u.plan = Some(uninstall::plan(
                    u.level,
                    &self.paths,
                    &self.config,
                    &self.install_inst,
                    &util::home_dir(),
                ));
                u.typed.clear();
            }
            let plan = u.plan.clone().unwrap();
            d.code(&plan.describe(), "What will be removed");
            let mut allowed = true;
            if plan.level == UninstallLevel::Everything {
                if !plan.refused.is_empty() {
                    allowed = false;
                } else {
                    if !plan.unpushed.is_empty() {
                        d.row(|r| {
                            r.text(
                                t("Some projects have work that isn't on GitHub.")
                                    .tone(doc::WARNING),
                            );
                            open_ws = r.button("Open folder");
                        });
                    }
                    d.setting("Type DELETE to confirm", "", |r| {
                        r.input_width("Type DELETE to confirm", &mut u.typed, "DELETE", 120);
                    });
                    d.row(|r| {
                        r.tick(
                            &mut u.permanent,
                            "Delete permanently instead of moving to the Trash",
                        );
                    });
                    allowed = u.typed.trim() == "DELETE";
                }
            }
            d.row(|r| {
                r.fill();
                cancel = r.button("Cancel");
                do_exec = r.add(
                    B::danger(&format!("Uninstall ({})", plan.level.label())).enabled(allowed),
                );
            });
            if open_ws {
                let _ = proc::xdg_open(&plan.workspace.display().to_string());
            }
        }
        if trash {
            let _ = proc::xdg_open("trash:/");
        }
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
        if cancel || closed {
            self.show_uninstall = false;
        }
    }
}
