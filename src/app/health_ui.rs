// SPDX-License-Identifier: GPL-3.0-or-later
//! The Health screen: the self-test, your tools, and how each part did.
use super::*;

impl App {
    /// Health → Your tools: what the family's checks use, and one Install.
    pub(super) fn tools_card(&mut self, d: &mut Doc) {
        if self.tools.is_none() && !self.tools_busy {
            self.tools = Some(Vec::new()); // surveying
            self.survey_tools();
        }
        let tools = self.tools.clone().unwrap_or_default();
        let missing = crate::tools::missing_packages(&tools);
        let mut install: Option<Vec<String>> = None;
        let mut check = false;
        let mut copied: Option<String> = None;
        let busy = self.tools_busy;
        let idle = self.busy.is_none() && !self.tools_busy;
        d.card(|d| {
            d.heading_with("Your tools", |r| {
                if missing.len() > 1 && !busy {
                    let label = format!("Install all missing ({})", missing.len());
                    if r.add(
                        B::button(&label)
                            .icon(ui::icon::DOWNLOAD)
                            .enabled(idle)
                            .tip(format!(
                                "Runs {} after you approve your password prompt",
                                crate::tools::pacman_command(&missing)
                            )),
                    ) {
                        install = Some(missing.clone());
                    }
                }
                check = r.button_icon(ui::icon::REFRESH, "Check again");
            });
            d.text(muted("What checks use on this computer. A missing one means some checks can't run here; GitHub still runs them.").small());
            if busy {
                d.row(|r| {
                    r.spinner();
                    r.text("Installing (approve the password prompt)…");
                });
            }
            if tools.is_empty() {
                d.text(muted("Looking…"));
                return;
            }
            for tl in &tools {
                d.setting(tl.name, tl.why, |r| match (&tl.version, tl.other_fix) {
                    (Some(v), _) => {
                        r.icon(ui::icon::CHECK, doc::SUCCESS);
                        r.text(t(v.as_str()).tone(doc::SUCCESS));
                    }
                    (None, Some(fix)) => {
                        r.text(t(fix).mono().small().tone(doc::WARNING));
                        if r.add(B::small("Copy").name(format!("Copy: {fix}"))) {
                            copied = Some(fix.to_string());
                        }
                    }
                    (None, None) => {
                        r.text(t("Missing").tone(doc::WARNING));
                        if !tl.package.is_empty()
                            && r.add(B::button("Install").enabled(idle).name(format!("Install {}", tl.name)))
                        {
                            install = Some(vec![tl.package.to_string()]);
                        }
                    }
                });
            }
        });
        if check {
            self.survey_tools();
        }
        if let Some(c) = copied {
            self.copy(&c);
            self.toast("Copied.");
        }
        if let Some(p) = install {
            self.install_tools(p, false);
        }
        d.space(8.0);
    }

    pub(super) fn health_screen(&mut self, d: &mut Doc) {
        let mut run = false;
        d.title("Health", &self.health.summary());
        d.space(8.0);
        // The self-test first: its button and its results in one place.
        let testing = self.selftest_running;
        let waiting = self.selftest_waiting;
        let last = self.last_selftest.clone();
        let rc = self.redact_ctx();
        let (mut copy_sum, mut copy_ai, mut open_report) = (false, false, false);
        d.card_active(testing, |d| {
            d.heading_with("Self-test", |r| {
                if testing {
                    r.spinner();
                    r.muted("Running… about a minute.");
                } else if waiting {
                    r.spinner();
                    r.muted("Waiting for the checks running now to finish.");
                }
            });
            d.text(muted("Tries every part of StowLock in a sandbox. It never touches your projects and never writes to GitHub; when you're signed in it also checks your sign-in, read-only.").small());
            d.space(4.0);
            d.row(|r| {
                run = r.button_enabled(!testing && !waiting, ui::icon::PLAY, "Run self-test");
            });
            if let Some((rep, path)) = &last {
                d.space(6.0);
                let (_, failed, _) = rep.counts();
                d.row(|r| {
                    if failed == 0 {
                        r.badge("Self-test passed", doc::SUCCESS);
                    } else {
                        r.badge("Self-test found problems", doc::ERROR);
                    }
                    r.text(t(rep.summary_line()).strong());
                });
                for c in rep.checks.iter().filter(|c| c.outcome != selftest::Outcome::Pass) {
                    let (word, tone) = if c.outcome == selftest::Outcome::Fail {
                        ("Failed", doc::ERROR)
                    } else {
                        ("Skipped", doc::MUTED)
                    };
                    d.text(t(format!("{word}: {} {} — {}", c.id, c.name, c.detail)).tone(tone).small());
                }
                d.row(|r| {
                    copy_sum = r.button_icon(ui::icon::COPY, "Copy summary");
                    if failed > 0 {
                        copy_ai = r.button_icon(ui::icon::COPY, "Copy AI fix prompt");
                    }
                    if path.is_some() {
                        open_report = r.button_icon(ui::icon::FILE_TEXT, "Open report");
                    }
                });
            }
        });
        if let Some((rep, path)) = &last {
            if copy_sum {
                self.copy(&report::redact(&rep.to_markdown(), &rc));
            }
            if copy_ai {
                self.copy(&report::redact(&rep.ai_prompts(), &rc));
            }
            if open_report {
                if let Some(p) = path {
                    let _ = proc::xdg_open(&p.display().to_string());
                }
            }
        }
        d.space(8.0);
        self.tools_card(d);
        d.heading("From your own use");
        d.text(muted("How each part did the last time you used it. \"Needs attention\" means the last try didn't finish; it clears when that part next works.").small());
        d.space(4.0);
        let cols = if d.width() > 900.0 {
            4
        } else if d.width() > 560.0 {
            3
        } else {
            2
        };
        let tiles: Vec<doc::Tile> = health::AREAS
            .iter()
            .map(|a| {
                let s = self.health.get(a);
                let tone = match s.status {
                    Health::Working => "ok",
                    Health::NeedsAttention => doc::WARNING,
                    Health::Broken => doc::ERROR,
                    Health::NotUsed => "idle",
                };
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
                doc::Tile {
                    title: a.to_string(),
                    tip: format!(
                        "{note}\n{} · {}",
                        s.source,
                        crate::clock::stamp(&s.checked_at)
                    ),
                    note,
                    tone,
                }
            })
            .collect();
        d.tiles(cols, tiles);
        if run {
            self.run_selftest();
        }
    }
}
