// SPDX-License-Identifier: GPL-3.0-or-later
//! The sidebar, and the History screen.
use super::*;

impl App {
    // ------------------------------------------------------------ sidebar

    /// The screens, with the list of projects under Stage.
    pub(super) fn sidebar(&mut self, d: &mut Doc) {
        let today = self.history.today().len();
        let (broken, attn) = self.health.counts();
        // Only attempts you haven't looked at yet; opening Projects clears it.
        let unseen = self.unseen_attempts();
        let items: [(Tab, &str, &str, Option<String>); 4] = [
            (Tab::Stage, ui::icon::UPLOAD, "Stage", None),
            (
                Tab::Projects,
                ui::icon::LAYERS,
                "Projects",
                (unseen > 0).then(|| format!("{unseen} new")),
            ),
            (
                Tab::History,
                ui::icon::HISTORY,
                "History",
                (today > 0).then(|| format!("{today} today")),
            ),
            (
                Tab::Health,
                ui::icon::ACTIVITY,
                "Health",
                (broken + attn > 0).then(|| format!("{}", broken + attn)),
            ),
        ];
        for (tab, icon, label, badge) in items {
            let on = self.tab == tab;
            let clicked = d.nav(icon, label, on, |r| {
                if let Some(b) = &badge {
                    r.badge(
                        b,
                        if tab == Tab::Health {
                            doc::WARNING
                        } else {
                            doc::ACCENT
                        },
                    );
                }
            });
            if clicked {
                if tab == Tab::Projects {
                    self.refresh_attempts();
                }
                self.tab = tab;
                self.scroll_top = true;
            }
            d.space(4.0);
            if tab == Tab::Stage {
                self.active_list(d);
            }
        }
    }

    /// The bottom of the sidebar: Find anything, Settings and your account.
    pub(super) fn sidebar_bottom(&mut self, d: &mut Doc) {
        let update = matches!(self.update, UpdateState::Available(_));
        if d.nav(ui::icon::SEARCH, "Find anything", false, |r| {
            r.badge("Ctrl K", doc::ACCENT)
        }) {
            self.palette = Some(help::Palette::default());
        }
        d.space(4.0);
        let on = self.tab == Tab::Settings || self.tab == Tab::Report;
        if d.nav(ui::icon::SLIDERS, "Settings", on, |r| {
            if update {
                r.badge("Update", doc::ACCENT);
            }
        }) {
            self.tab = Tab::Settings;
            self.scroll_top = true;
        }
        d.space(10.0);
        let signed_in = self.env.login.clone();
        let who = signed_in
            .clone()
            .map(|l| format!("{l} · signed in"))
            .unwrap_or_else(|| "Not signed in".into());
        // The sidebar is narrow and a link doesn't wrap: a long GitHub name
        // (up to 39 letters) is shortened here; the tip has it in full.
        let shown = match &signed_in {
            Some(l) if who.chars().count() > 24 => {
                let short: String = l.chars().take(20).collect();
                if short.len() < l.len() {
                    format!("{short}…")
                } else {
                    short
                }
            }
            _ => who.clone(),
        };
        let mut open = false;
        d.row(|r| {
            r.orb(if signed_in.is_some() {
                "ok"
            } else {
                doc::WARNING
            });
            open = r.add(
                B::link(&shown)
                    .name(format!("{who}: account and updates"))
                    .tip(format!("{who}: account and updates")),
            );
        });
        if open {
            self.tab = Tab::Settings;
            self.scroll_top = true;
        }
    }

    // ------------------------------------------------------------ history

    pub(super) fn history_screen(&mut self, d: &mut Doc) {
        d.title("History", "Every push and archive, newest first.");
        d.space(8.0);
        let mut pushes = self.history.pushes.clone();
        pushes.reverse();
        if pushes.is_empty() {
            d.card(|d| {
                d.space(12.0);
                d.row(|r| {
                    r.fill();
                    r.icon(ui::icon::HISTORY, doc::MUTED);
                    r.fill();
                });
                d.text(t("Nothing pushed yet").heading().center());
                d.text(
                    muted("Pushes and archives show up here, so you can see what went where.")
                        .center(),
                );
                d.space(12.0);
            });
            return;
        }
        // The last 90 days; older pushes are kept and shown on request.
        let cutoff = (chrono::Local::now() - chrono::Duration::days(90))
            .format("%Y-%m-%d")
            .to_string();
        let older = pushes.iter().filter(|r| r.date() < cutoff.as_str()).count();
        if !self.history_all {
            pushes.retain(|r| r.date() >= cutoff.as_str());
        }
        let mut last_date = String::new();
        let mut toggle = false;
        d.card(|d| {
            if pushes.is_empty() {
                d.text(muted("Nothing pushed in the last 90 days."));
            }
            for (i, r) in pushes.iter().take(500).enumerate() {
                if r.date() != last_date {
                    last_date = r.date().to_string();
                    if i > 0 {
                        d.space(6.0);
                    }
                    d.heading(&crate::clock::day(&last_date));
                }
                self.today_row(d, r);
            }
            if older > 0 {
                d.space(6.0);
                let label = if self.history_all {
                    "Show only the last 90 days".to_string()
                } else {
                    format!(
                        "Show older ({older} push{})",
                        if older == 1 { "" } else { "es" }
                    )
                };
                d.row(|r| toggle = r.button(&label));
            }
        });
        if toggle {
            self.history_all = !self.history_all;
        }
    }

    // ------------------------------------------------------------ settings parts

    pub(super) fn appearance_and_updates(&mut self, d: &mut Doc) {
        self.jump_here(d, "Updates");
        d.card(|d| {
            d.heading("Updates");
            let help = if self.config.beta_updates() {
                "Beta: every newer version, betas included. Never offers an older one."
            } else {
                "Stable: full releases only. Betas are skipped."
            };
            let mut sel = usize::from(self.config.beta_updates());
            let mut changed = false;
            d.setting("Update channel", help, |r| {
                changed = r.segmented("Update channel", &["Stable", "Beta"], &mut sel);
            });
            if changed {
                self.config.update_channel = if sel == 1 { "beta".into() } else { "stable".into() };
                if matches!(self.update, UpdateState::Available(_)) {
                    self.update = UpdateState::None;
                }
            }
            d.setting_switch(
                &mut self.config.check_for_updates,
                "Check when StowLock opens",
                "Looks for a newer StowLock at most every 6 hours.",
            );
            let note = self
                .update_note
                .clone()
                .unwrap_or_else(|| format!("This is StowLock {APP_VERSION}."));
            let can_check = self.pacman_pkg.is_none();
            let mut check_now = false;
            d.setting("Look for an update", &note, |r| {
                check_now = r.button_enabled(can_check, ui::icon::REFRESH, "Check now");
            });
            if check_now {
                self.check_updates(true);
            }
            if let UpdateState::Available(rel) = &self.update {
                let label = rel.label();
                let tag = rel.tag.clone();
                let aur = self.pacman_pkg.is_some();
                let mut go = false;
                d.banner(doc::ACCENT, |d| {
                    d.row(|r| {
                        r.text(format!("StowLock {label} is available."));
                        if !aur {
                            r.fill();
                            go = r.primary(&format!("Update to {label}"), true);
                        }
                    });
                });
                if go {
                    self.apply_update(tag);
                }
            }
            if let Some(pkg) = &self.pacman_pkg {
                d.inset(|d| d.text(format!("Installed from the AUR ({pkg}). Updates come through your AUR helper, for example paru or yay.")));
            } else if let Some(prev) = updater::previous_version(&self.paths) {
                let help = format!("Version {prev} is kept from before the last update.");
                let mut back = false;
                d.setting("Previous version", &help, |r| {
                    back = r.button_icon(ui::icon::UNDO, &format!("Go back to {prev}"));
                });
                if back {
                    self.start_rollback();
                }
            }
            let line = match &self.rust {
                Some(r) => r.line(),
                None => "Not checked yet.".into(),
            };
            let busy = self.rust_busy;
            let can_update = matches!(
                self.rust,
                Some(crate::rustcheck::RustState::UpdateAvailable { .. })
                    | Some(crate::rustcheck::RustState::NoDefault)
            );
            let (mut check, mut update) = (false, false);
            d.setting("Rust", &line, |r| {
                check = r.button_enabled(!busy, ui::icon::REFRESH, "Check Rust");
                if can_update {
                    update = r.button_enabled(!busy, "", "Update Rust");
                }
            });
            if check {
                self.rust_later = false;
                self.check_rust();
            }
            if update {
                self.update_rust();
            }
            d.setting_switch(
                &mut self.config.rust_update_check,
                "Check for a newer Rust once a day",
                "Uses rustup.",
            );
            d.setting_switch(
                &mut self.config.desktop_notifications,
                "Desktop notifications",
                "When checks, a push or GitHub's build finish while StowLock isn't in front.",
            );
            d.space(4.0);
            if self.folded(d, "updates-advanced", "Advanced", "Update source") {
                d.setting("Update source", "The repo StowLock updates from.", |r| {
                    r.input_mono("Update source", &mut self.config.update_repo, "owner/repo");
                });
            }
        });
        d.space(8.0);
        self.jump_here(d, "Appearance");
        d.card(|d| {
            d.heading("Appearance");
            let mut sel = match self.config.theme.as_str() {
                "light" => 1,
                "dark" => 2,
                _ => 0,
            };
            let mut changed = false;
            d.setting("Theme", "", |r| {
                changed = r.segmented("Theme", &["Follow system", "Light", "Dark"], &mut sel);
            });
            if changed {
                self.config.theme = ["", "light", "dark"][sel].to_string();
            }
            d.setting_switch(
                &mut self.config.plain_look,
                "Plain look",
                "Flat colours instead of the rendered cards, buttons and backdrop.",
            );
            d.setting_switch(
                &mut self.config.clock_24h,
                "24-hour clock",
                "Show times as 19:42 instead of 7:42 PM. Logs and bug reports always use 24-hour times.",
            );
            // Only matters on a Wayland desktop that has XWayland as well.
            let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
                && std::env::var_os("DISPLAY").is_some();
            if wayland {
                let help = if self.config.use_xwayland {
                    "So zips can be dropped on the window. Takes effect the next time StowLock starts. If text looks soft with display scaling, turn on KDE's System Settings › Display & Monitor › Legacy applications (X11): \"Apply scaling themselves\"."
                } else {
                    "Native Wayland is sharp at any scaling, but dropping zips won't work (Ctrl+V, Choose a .zip and Downloads still do). Takes effect the next time StowLock starts."
                };
                d.setting_switch(&mut self.config.use_xwayland, "Open through XWayland", help);
            }
        });
    }

    /// A section that folds away (Advanced), remembered while StowLock runs.
    /// True when it's open.
    pub(super) fn folded(
        &mut self,
        d: &mut Doc,
        key: &'static str,
        title: &str,
        summary: &str,
    ) -> bool {
        let open = self.folds.contains(key);
        if d.fold(title, summary, open) {
            if open {
                self.folds.remove(key);
            } else {
                self.folds.insert(key);
            }
        }
        self.folds.contains(key)
    }
}
