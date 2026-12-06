// SPDX-License-Identifier: GPL-3.0-or-later
//! The bug report screen.
use super::*;

impl App {
    // ------------------------------------------------------------ bug report

    pub(super) fn report_screen(&mut self, d: &mut Doc) {
        let mut rebuild = false;
        let mut download = false;
        d.title(
            "Bug report",
            "Everything needed to fix a problem, with your personal details hidden.",
        );
        d.space(8.0);
        // ---- the report itself first: what gets shared, and the buttons
        let (mut copy, mut issue, mut keep, mut logs, mut open_saved) =
            (false, false, false, false, false);
        let saving = self.bug.saving;
        let saved_to = self.bug.saved_to.clone();
        let file_name = report::bug_report_file_name(&self.bug.created);
        let preview = self.bug.preview.clone();
        d.card(|d| {
            d.row(|r| {
                r.text(t(&file_name).mono().muted().elide());
                r.fill();
            });
            d.text(muted("Preview: exactly what gets shared.").small());
            d.code(&preview, "Bug report preview");
            d.space(4.0);
            d.row(|r| {
                // Save and Copy are the main actions; the public GitHub issue
                // comes after, with a warning before it opens.
                download = r.add(
                    B::primary("Save to file…")
                        .icon(ui::icon::DOWNLOAD)
                        .enabled(!saving)
                        .tip("Save the report as a .txt file"),
                );
                copy = r.add(
                    B::primary("Copy report")
                        .icon(ui::icon::COPY)
                        .tip("Copy the report, private things already hidden"),
                );
                if saving {
                    r.spinner();
                }
            });
            d.row(|r| {
                issue = r.add(
                    B::button("Open a GitHub issue…")
                        .icon(ui::icon::EXTERNAL)
                        .tip("Opens a GitHub issue (asks first)"),
                );
                keep = r.add(
                    B::button("Keep a copy")
                        .icon(ui::icon::SAVE)
                        .tip("Keep a copy in StowLock's reports folder"),
                );
                logs = r.add(
                    B::button("Open log folder")
                        .icon(ui::icon::FOLDER)
                        .tip("StowLock's log and saved reports"),
                );
            });
            if let Some(p) = &saved_to {
                d.banner(doc::SUCCESS, |d| {
                    d.text(format!("Downloaded to {}", util::tilde(p)));
                    d.row(|r| open_saved = r.button_icon(ui::icon::FOLDER_OPEN, "Open folder"));
                });
            }
        });
        if self.bug.confirm_issue {
            self.confirm_issue_banner(d);
        }
        if copy {
            self.copy(&self.bug.preview);
            self.toast("Copied. Paste it into a GitHub issue or an AI chat.");
        }
        if issue {
            self.bug.confirm_issue = true;
            self.bug.issue_private = None;
        }
        if keep {
            match report::save_report(&self.paths, "bugreport", &self.bug.preview) {
                Ok(p) => self.toast(&format!("Saved {}", util::tilde(&p))),
                Err(e) => self.fail(&e, "report"),
            }
        }
        if logs {
            let _ = std::fs::create_dir_all(self.paths.reports_dir());
            let _ = proc::xdg_open(&self.paths.state_dir.display().to_string());
        }
        if open_saved {
            if let Some(p) = &saved_to {
                let folder = p
                    .parent()
                    .map(|f| f.display().to_string())
                    .unwrap_or_default();
                let _ = proc::xdg_open(&folder);
            }
        }
        // ---- what to say, and what goes in
        let bug = &mut self.bug;
        d.card(|d| {
            d.heading("What happened?");
            d.text(muted("Optional. A sentence or two helps a lot.").small());
            d.row(|r| {
                rebuild |= r
                    .multiline(
                        "What were you doing?",
                        &mut bug.what,
                        "What were you doing?",
                        3,
                    )
                    .changed
            });
            d.row(|r| {
                rebuild |= r
                    .multiline(
                        "What did you expect to happen?",
                        &mut bug.expected,
                        "What did you expect to happen?",
                        2,
                    )
                    .changed
            });
        });
        let excluded = self.bug.excluded.clone();
        let mut toggled: Option<(String, bool)> = None;
        d.card(|d| {
            d.heading("Include");
            for sec in REPORT_SECTIONS {
                let mut on = !excluded.iter().any(|x| x == sec);
                d.row(|r| {
                    if r.tick(&mut on, sec) {
                        toggled = Some((sec.to_string(), on));
                    }
                });
            }
            d.text(muted("System details and StowLock's version are always included.").small());
        });
        if let Some((sec, on)) = toggled {
            if on {
                self.bug.excluded.retain(|x| *x != sec);
            } else {
                self.bug.excluded.push(sec);
            }
            rebuild = true;
        }
        let hidden = self.bug.hidden;
        let mut remove: Option<usize> = None;
        let mut add_word = false;
        let words = self.config.report_hide_words.clone();
        let bug = &mut self.bug;
        d.card(|d| {
            d.heading("Hidden before it leaves your computer");
            d.text(t(format!("{hidden} {} hidden in this report", if hidden == 1 { "detail" } else { "details" })).strong().tone(doc::ACCENT));
            for line in [
                "Your username, home folder and computer name",
                "GitHub account, organisations and repo names",
                "Project names and file names, emails, IP and MAC addresses",
                "Tokens, keys and anything that looks like a secret",
            ] {
                d.text(muted(format!("•  {line}")).small());
            }
            d.space(6.0);
            d.text(t("Also hide these words").strong());
            if !words.is_empty() {
                d.row(|r| {
                    for (i, w) in words.iter().enumerate() {
                        if r.add(B::small(&format!("{w}  {}", ui::icon::X)).name(format!("Stop hiding {w}")).tip("Stop hiding this word")) {
                            remove = Some(i);
                        }
                    }
                    r.fill();
                });
            }
            d.row(|r| {
                add_word = r.input("A word to hide", &mut bug.hide_input, "Type a word and press Enter").enter;
            });
            d.row(|r| {
                rebuild |= r.tick(&mut bug.include_public, "Show public repo names");
                rebuild |= r.tick(&mut bug.include_username, "Show my GitHub username");
            });
            d.text(muted("Nothing is ever sent automatically. The report only leaves your computer when you copy, save or download it. Your typed note is hidden the same way.").small());
        });
        if let Some(i) = remove {
            self.config.report_hide_words.remove(i);
            rebuild = true;
        }
        if add_word {
            let w = self.bug.hide_input.trim().to_string();
            if !w.is_empty() && !self.config.report_hide_words.contains(&w) {
                self.config.report_hide_words.push(w);
                rebuild = true;
            }
            self.bug.hide_input.clear();
        }
        let crashes = self.bug.crashes;
        let mut open_crashes = false;
        d.card(|d| {
            d.heading("Crash reports");
            d.text(muted(if crashes == 0 {
                "No crashes recorded. If StowLock ever closes unexpectedly, a report with your details hidden is kept here for you to send.".to_string()
            } else {
                format!("{crashes} crash report(s) kept, with your details hidden.")
            }).small());
            if crashes > 0 {
                d.row(|r| open_crashes = r.button_icon(ui::icon::FOLDER_OPEN, "Open folder"));
            }
        });
        if open_crashes {
            let _ = proc::xdg_open(&self.paths.reports_dir().display().to_string());
        }
        if rebuild {
            self.refresh_bug_preview();
        }
        if download {
            self.download_bug_report();
        }
    }
}
