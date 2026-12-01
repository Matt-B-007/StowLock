// SPDX-License-Identifier: GPL-3.0-or-later
//! The App's health ui code (part of the StowLock window).
use super::*;

impl App {
    /// Health → Your tools: what the family's checks use, and one Install.
    pub(super) fn tools_card(&mut self, ui: &mut egui::Ui) {
        if self.tools.is_none() && !self.tools_busy {
            self.tools = Some(Vec::new()); // surveying
            self.survey_tools();
        }
        let tools = self.tools.clone().unwrap_or_default();
        let missing = crate::tools::missing_packages(&tools);
        let mut install: Option<Vec<String>> = None;
        ui::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui::section_title(ui, "Your tools");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::button(ui, ui::icon::REFRESH, "Check again").clicked() {
                        self.survey_tools();
                    }
                    if missing.len() > 1 && !self.tools_busy {
                        let label = format!("Install all missing ({})", missing.len());
                        if ui::button_enabled(ui, self.busy.is_none(), ui::icon::DOWNLOAD, &label)
                            .on_hover_text(format!(
                                "Runs {} after you approve your password prompt",
                                crate::tools::pacman_command(&missing)
                            ))
                            .clicked()
                        {
                            install = Some(missing.clone());
                        }
                    }
                });
            });
            ui.add(egui::Label::new(ui::muted("What checks use on this computer. A missing one means some checks can't run here; GitHub still runs them.").size(ui::SMALL)).wrap());
            if self.tools_busy {
                ui.horizontal(|ui| {
                    ui::spinner(ui);
                    ui.label("Installing (approve the password prompt)…");
                });
            }
            if tools.is_empty() {
                ui.label(ui::muted("Looking…"));
                return;
            }
            let idle = self.busy.is_none() && !self.tools_busy;
            for t in &tools {
                ui::setting(ui, t.name, t.why, |ui| match (&t.version, t.other_fix) {
                    (Some(v), _) => {
                        ui.label(
                            RichText::new(format!("{} {v}", ui::icon::CHECK)).color(SUCCESS()),
                        );
                    }
                    (None, Some(fix)) => {
                        ui.label(ui::mono(fix).size(ui::SMALL).color(WARNING()));
                        if ui::small_btn(ui, "Copy").clicked() {
                            ui.ctx().copy_text(fix.to_string());
                            self.toast("Copied.");
                        }
                    }
                    (None, None) => {
                        ui.label(RichText::new("Missing").color(WARNING()));
                        if !t.package.is_empty()
                            && ui::named(
                                ui.add_enabled(idle, egui::Button::new("Install")),
                                &format!("Install {}", t.name),
                            )
                            .clicked()
                        {
                            install = Some(vec![t.package.to_string()]);
                        }
                    }
                });
            }
        });
        if let Some(p) = install {
            self.install_tools(p, false);
        }
        ui.add_space(8.0);
    }

    pub(super) fn health_screen(&mut self, ui: &mut egui::Ui) {
        let mut run = false;
        ui::title(ui, "Health", &self.health.summary());
        ui.add_space(8.0);
        // The self-test first: its button and its results in one place.
        let testing = self.selftest_running;
        ui::card_active(ui, testing, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui::section_title(ui, "Self-test");
                if testing {
                    ui::spinner(ui);
                    ui.label(ui::muted("Running… about a minute."));
                } else if self.selftest_waiting {
                    ui::spinner(ui);
                    ui.label(ui::muted("Waiting for the checks running now to finish."));
                }
            });
            ui.add(egui::Label::new(ui::muted("Tries every part of StowLock in a sandbox. It never touches your projects and never writes to GitHub; when you're signed in it also checks your sign-in, read-only.").size(ui::SMALL)).wrap());
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui::button_enabled(
                    ui,
                    !self.selftest_running && !self.selftest_waiting,
                    ui::icon::PLAY,
                    "Run self-test",
                )
                .clicked()
                {
                    run = true;
                }
            });
            if let Some((r, path)) = &self.last_selftest {
                ui.add_space(6.0);
                let (_, failed, _) = r.counts();
                ui.horizontal_wrapped(|ui| {
                    if failed == 0 {
                        ui::badge(ui, "Self-test passed", SUCCESS());
                    } else {
                        ui::badge(ui, "Self-test found problems", ERROR());
                    }
                    ui.add(egui::Label::new(RichText::new(r.summary_line()).strong()).wrap());
                });
                for c in r
                    .checks
                    .iter()
                    .filter(|c| c.outcome != selftest::Outcome::Pass)
                {
                    let (word, col) = if c.outcome == selftest::Outcome::Fail {
                        ("Failed", ERROR())
                    } else {
                        ("Skipped", MUTED())
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{word}: {} {} — {}", c.id, c.name, c.detail))
                                .color(col)
                                .size(ui::SMALL),
                        )
                        .wrap(),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if ui::button(ui, ui::icon::COPY, "Copy summary").clicked() {
                        let text = report::redact(&r.to_markdown(), &self.redact_ctx());
                        ui.ctx().copy_text(text);
                    }
                    if failed > 0 && ui::button(ui, ui::icon::COPY, "Copy AI fix prompt").clicked()
                    {
                        ui.ctx()
                            .copy_text(report::redact(&r.ai_prompts(), &self.redact_ctx()));
                    }
                    if let Some(p) = path {
                        if ui::button(ui, ui::icon::FILE_TEXT, "Open report").clicked() {
                            let _ = proc::xdg_open(&p.display().to_string());
                        }
                    }
                });
            }
        });
        ui.add_space(8.0);
        self.tools_card(ui);
        ui::section_title(ui, "From your own use");
        ui.add(egui::Label::new(ui::muted("How each part did the last time you used it. \"Needs attention\" means the last try didn't finish; it clears when that part next works.").size(ui::SMALL)).wrap());
        ui.add_space(4.0);
        let cols = if ui.available_width() > 900.0 {
            4
        } else if ui.available_width() > 560.0 {
            3
        } else {
            2
        };
        let cw = (ui.available_width() - 10.0 * (cols as f32 - 1.0)) / cols as f32;
        egui::Grid::new("health")
            .num_columns(cols)
            .spacing([10.0, 10.0])
            .min_col_width(cw)
            .max_col_width(cw)
            .show(ui, |ui| {
                for (i, a) in health::AREAS.iter().enumerate() {
                    let s = self.health.get(a);
                    let col = match s.status {
                        Health::Working => SUCCESS(),
                        Health::NeedsAttention => WARNING(),
                        Health::Broken => ERROR(),
                        Health::NotUsed => BORDER(),
                    };
                    ui::card(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(
                                    egui::vec2(10.0, 10.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().circle_filled(r.center(), 4.0, col);
                                ui.add(egui::Label::new(ui::semibold(*a, ui::BODY)).truncate());
                            });
                            let note = if s.status == Health::NotUsed {
                                "Not used yet".to_string()
                            } else if s.hint.is_empty() {
                                format!(
                                    "{} · {}",
                                    s.status.label(),
                                    crate::clock::stamp(&s.checked_at)
                                )
                            } else {
                                format!("{} · {}", s.status.label(), s.hint)
                            };
                            ui.add(egui::Label::new(ui::muted(&note).size(ui::SMALL)).truncate())
                                .on_hover_text(format!(
                                    "{note}\n{} · {}",
                                    s.source,
                                    crate::clock::stamp(&s.checked_at)
                                ));
                        })
                    });
                    if (i + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });
        if run {
            self.run_selftest();
        }
    }
}
