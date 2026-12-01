// SPDX-License-Identifier: GPL-3.0-or-later
//! The App's sidebar code (part of the StowLock window).
use super::*;

impl App {
    // ------------------------------------------------------------ sidebar

    pub(super) fn sidebar(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        let compact = ctx.content_rect().width() < 820.0;
        let logo = self
            .logo
            .get_or_insert_with(|| {
                ctx.load_texture(
                    "stowlock-logo",
                    egui::ColorImage::from_rgba_unmultiplied([64, 64], &crate::icon::rgba(64)),
                    egui::TextureOptions::LINEAR,
                )
            })
            .clone();
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(if compact { 68.0 } else { 236.0 })
            .frame(
                egui::Frame::new()
                    .fill(ui::SIDE())
                    .inner_margin(egui::Margin::symmetric(12, 18))
                    .stroke(egui::Stroke::new(1.0_f32, BORDER())),
            )
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    // No tile now, so a little smaller to sit evenly beside the name.
                    ui.add(egui::Image::new(&logo).fit_to_exact_size(egui::vec2(26.0, 26.0)));
                    if !compact {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(ui::semibold("StowLock", ui::HEADING));
                            ui.label(ui::muted(format!("v{APP_VERSION}")).size(ui::SMALL));
                        });
                    }
                });
                ui.add_space(18.0);
                let today = self.history.today().len();
                let (broken, attn) = self.health.counts();
                // Only attempts you haven't looked at yet; opening Projects clears it.
                let unseen = self.unseen_attempts();
                let update = matches!(self.update, UpdateState::Available(_));
                let items: [(Tab, &str, &str, Option<String>); 4] = [
                    (Tab::Stage, ui::icon::UPLOAD, "Stage", None),
                    (
                        Tab::Projects,
                        ui::icon::LAYERS,
                        "Projects",
                        // The build's time is in the project's row above.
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
                ui.spacing_mut().item_spacing.y = 4.0;
                // In the narrow sidebar the list is hidden: Stage shows how many.
                let active = self.slot_count();
                for (tab, icon, label, badge) in items {
                    let badge = if tab == Tab::Stage && compact && active > 0 {
                        Some(active.to_string())
                    } else {
                        badge
                    };
                    let on = self.tab == tab;
                    if ui::nav_item(ui, icon, label, on, badge.as_deref(), compact).clicked() {
                        if tab == Tab::Projects {
                            self.refresh_attempts();
                        }
                        self.tab = tab;
                        self.scroll_top = true;
                    }
                    if tab == Tab::Stage {
                        self.active_list(ui, compact);
                    }
                }
                // Bottom: your account, Settings, and Find anything.
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    let signed_in = self.env.login.clone();
                    let dot = if signed_in.is_some() {
                        ui::SUCCESS()
                    } else {
                        WARNING()
                    };
                    let who = signed_in
                        .clone()
                        .map(|l| format!("{l} · signed in"))
                        .unwrap_or_else(|| "Not signed in".into());
                    let resp = ui
                        .horizontal(|ui| {
                            ui.add_space(10.0);
                            let (r, _) = ui
                                .allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                            ui.painter().circle_filled(r.center(), 4.0, dot);
                            if !compact {
                                ui.add(
                                    egui::Label::new(ui::muted(&who).size(ui::SMALL)).truncate(),
                                );
                            }
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!("{who}: account and updates"));
                    if resp.clicked() {
                        self.tab = Tab::Settings;
                    }
                    ui.add_space(8.0);
                    if ui::nav_item(
                        ui,
                        ui::icon::SLIDERS,
                        "Settings",
                        self.tab == Tab::Settings || self.tab == Tab::Report,
                        update.then_some("Update"),
                        compact,
                    )
                    .on_hover_text("Settings, help and bug reports · Ctrl+,")
                    .clicked()
                    {
                        self.tab = Tab::Settings;
                        self.scroll_top = true;
                    }
                    let find = if compact {
                        ui::nav_item(ui, ui::icon::SEARCH, "Find anything", false, None, true)
                    } else {
                        ui::nav_item(
                            ui,
                            ui::icon::SEARCH,
                            "Find anything",
                            false,
                            Some("Ctrl K"),
                            false,
                        )
                    };
                    if find
                        .on_hover_text("Find any command by typing · Ctrl+K")
                        .clicked()
                    {
                        self.palette = Some(help::Palette::default());
                    }
                });
            });
    }

    // ------------------------------------------------------------ history

    pub(super) fn history_screen(&mut self, ui: &mut egui::Ui) {
        ui::title(ui, "History", "Every push and archive, newest first.");
        ui.add_space(8.0);
        let mut pushes = self.history.pushes.clone();
        pushes.reverse();
        if pushes.is_empty() {
            ui::card(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(16.0);
                    ui.label(RichText::new(ui::icon::HISTORY).size(30.0).color(MUTED()));
                    ui.label(ui::semibold("Nothing pushed yet", ui::HEADING));
                    ui.label(ui::muted(
                        "Pushes and archives show up here, so you can see what went where.",
                    ));
                    ui.add_space(16.0);
                });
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
        ui::card(ui, |ui| {
            if pushes.is_empty() {
                ui.label(ui::muted("Nothing pushed in the last 90 days."));
            }
            for r in pushes.iter().take(500) {
                if r.date() != last_date {
                    last_date = r.date().to_string();
                    if ui.cursor().top() > ui.min_rect().top() + 30.0 {
                        ui.add_space(6.0);
                    }
                    ui::section_title(ui, &crate::clock::day(&last_date));
                }
                self.today_row(ui, r);
            }
            if older > 0 {
                ui.add_space(6.0);
                let label = if self.history_all {
                    "Show only the last 90 days".to_string()
                } else {
                    format!(
                        "Show older ({older} push{})",
                        if older == 1 { "" } else { "es" }
                    )
                };
                toggle = ui.button(label).clicked();
            }
        });
        if toggle {
            self.history_all = !self.history_all;
        }
    }

    // ------------------------------------------------------------ settings parts

    pub(super) fn appearance_and_updates(&mut self, ui: &mut egui::Ui) {
        self.jump_here(ui, "Updates");
        ui::card(ui, |ui| {
            ui::section_title(ui, "Updates");
            ui::setting(
                ui,
                "Update channel",
                if self.config.beta_updates() {
                    "Beta: every newer version, betas included. Never offers an older one."
                } else {
                    "Stable: full releases only. Betas are skipped."
                },
                |ui| {
                    let sel = usize::from(self.config.beta_updates());
                    if let Some(i) = ui::segmented(ui, &["Stable", "Beta"], sel, 200.0) {
                        self.config.update_channel = if i == 1 {
                            "beta".into()
                        } else {
                            "stable".into()
                        };
                        if matches!(self.update, UpdateState::Available(_)) {
                            self.update = UpdateState::None;
                        }
                    }
                },
            );
            ui::setting_switch(
                ui,
                &mut self.config.check_for_updates,
                "Check when StowLock opens",
                "Looks for a newer StowLock at most every 6 hours.",
            );
            let note = self
                .update_note
                .clone()
                .unwrap_or_else(|| format!("This is StowLock {APP_VERSION}."));
            let can_check = self.pacman_pkg.is_none();
            ui::setting(ui, "Look for an update", &note, |ui| {
                if ui::button_enabled(ui, can_check, ui::icon::REFRESH, "Check now").clicked() {
                    self.check_updates(true);
                }
            });
            if let UpdateState::Available(rel) = &self.update {
                let label = rel.label();
                let tag = rel.tag.clone();
                ui::banner(ui, ACCENT(), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("StowLock {label} is available."));
                        if self.pacman_pkg.is_none()
                            && ui::primary(ui, &format!("Update to {label}"), true).clicked()
                        {
                            self.apply_update(tag.clone());
                        }
                    });
                });
            }
            if let Some(pkg) = &self.pacman_pkg {
                ui::inset(ui, |ui| {
                    ui.add(egui::Label::new(format!("Installed from the AUR ({pkg}). Updates come through your AUR helper, for example paru or yay.")).wrap());
                });
            } else if let Some(prev) = updater::previous_version(&self.paths) {
                let help = format!("Version {prev} is kept from before the last update.");
                ui::setting(ui, "Previous version", &help, |ui| {
                    if ui::button(ui, ui::icon::UNDO, &format!("Go back to {prev}")).clicked() {
                        self.start_rollback();
                    }
                });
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
            ui::setting(ui, "Rust", &line, |ui| {
                check = ui::button_enabled(ui, !busy, ui::icon::REFRESH, "Check Rust").clicked();
                if can_update {
                    update = ui::button_enabled(ui, !busy, "", "Update Rust").clicked();
                }
            });
            if check {
                self.rust_later = false;
                self.check_rust();
            }
            if update {
                self.update_rust();
            }
            ui::setting_switch(
                ui,
                &mut self.config.rust_update_check,
                "Check for a newer Rust once a day",
                "Uses rustup.",
            );
            ui::setting_switch(
                ui,
                &mut self.config.desktop_notifications,
                "Desktop notifications",
                "When a push or GitHub's build finishes while StowLock isn't in front.",
            );
            ui.add_space(4.0);
            egui::CollapsingHeader::new(ui::muted("Advanced"))
                .id_salt("adv")
                .show(ui, |ui| {
                    ui::setting(
                        ui,
                        "Update source",
                        "The repo StowLock updates from.",
                        |ui| {
                            ui::named(
                                ui.add_sized(
                                    [300.0, 32.0],
                                    egui::TextEdit::singleline(&mut self.config.update_repo)
                                        .font(egui::TextStyle::Monospace),
                                ),
                                "Update source",
                            );
                        },
                    );
                });
        });
        ui.add_space(8.0);
        self.jump_here(ui, "Appearance");
        ui::card(ui, |ui| {
            ui::section_title(ui, "Appearance");
            ui::setting(ui, "Theme", "", |ui| {
                let sel = match self.config.theme.as_str() {
                    "light" => 1,
                    "dark" => 2,
                    _ => 0,
                };
                if let Some(i) = ui::segmented(ui, &["Follow system", "Light", "Dark"], sel, 320.0)
                {
                    self.config.theme = ["", "light", "dark"][i].to_string();
                }
            });
            ui::setting_switch(
                ui,
                &mut self.config.plain_look,
                "Plain look",
                "No dot pattern behind the screens.",
            );
            ui::setting_switch(
                ui,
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
                ui::setting_switch(
                    ui,
                    &mut self.config.use_xwayland,
                    "Open through XWayland",
                    help,
                );
            }
        });
    }
}
