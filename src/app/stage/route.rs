// SPDX-License-Identifier: GPL-3.0-or-later
//! Where it goes and the details: the route and release cards.
use super::*;

impl App {
    pub(in crate::app) fn routing_card(&mut self, d: &mut Doc) {
        let mut slug_changed = false;
        let mut owner_changed = false;
        let staged = self.session.stage.is_some();
        let dest = if self.session.archive_only {
            format!("~/…/_archive/{}/", self.session.slug)
        } else {
            format!(
                "{}/{}",
                util::tilde(&self.config.workspace()),
                self.session.slug
            )
        };
        let remote = if self.session.archive_only {
            "not pushed".to_string()
        } else {
            format!(
                "github.com/{}/{}",
                if self.session.owner.is_empty() {
                    "<sign in>"
                } else {
                    &self.session.owner
                },
                self.session.slug
            )
        };
        let remote_tone = if self.session.archive_only {
            doc::MUTED
        } else {
            doc::ACCENT
        };
        // Only repos that are on GitHub now; local folders stand in only
        // when GitHub's list couldn't be loaded.
        let gh_list = self.github_repos(&self.session.owner).cloned();
        let from_github = gh_list.is_some();
        let mut names: Vec<String> =
            gh_list.unwrap_or_else(|| self.projects.iter().map(|p| p.slug.clone()).collect());
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let owner_key = self.session.owner.to_ascii_lowercase();
        let loading = self.repos_loading.contains(&owner_key);
        let stale = self.repos_stale.contains(&owner_key);
        let note = if loading {
            "Loading your repos from GitHub…".to_string()
        } else if !from_github {
            "Couldn't reach GitHub: showing folders on this computer".to_string()
        } else if stale {
            "Couldn't reach GitHub: this list may be out of date".to_string()
        } else if names.is_empty() {
            "No repos on GitHub yet".to_string()
        } else {
            format!("Or pick one of yours on GitHub ({})", self.session.owner)
        };
        let mut owners: Vec<String> = self.env.accounts.iter().map(|a| a.login.clone()).collect();
        if let Some(l) = &self.env.login {
            if !owners.contains(l) {
                owners.insert(0, l.clone());
            }
        }
        owners.extend(self.env.orgs.iter().cloned());
        let mut reload = false;
        let archive_only = self.session.archive_only;
        let sess = &mut self.session;
        d.card(|d| {
            // The zip and the NEW REPO / BETA badges are in the header above.
            d.heading("Where it goes");
            // One line per hop so long names shorten with … instead of
            // breaking mid-word.
            for (label, text, tone) in [("Folder", &dest, doc::NORMAL), ("GitHub", &remote, remote_tone)] {
                d.row(|r| {
                    r.text(muted(label).width(90));
                    r.text(t(text).mono().tone(tone).elide().tip(text.as_str()));
                });
            }
            d.space(4.0);
            d.setting("Repo name", &note, |r| {
                let typed = r.input_enabled("Repository name", &mut sess.slug, "my-project", !staged);
                if typed.changed {
                    // Existing repos keep their exact name; anything else is
                    // formatted as it's typed (no capitals, spaces → hyphens).
                    let now = sess.slug.clone();
                    if !names.iter().any(|n| n == &now) {
                        sess.slug = detect::format_typing(&now);
                    }
                    slug_changed = true;
                }
                if typed.enter && !names.iter().any(|n| n == &sess.slug) {
                    let fin = detect::finish_name(&sess.slug);
                    if fin != sess.slug {
                        sess.slug = fin;
                        slug_changed = true;
                    }
                }
                let mut options = vec!["Existing…".to_string()];
                options.extend(names.iter().cloned());
                let mut sel = names.iter().position(|n| *n == sess.slug).map_or(0, |i| i + 1);
                if r.combo_enabled("Existing repository", &options, &mut sel, !staged) && sel > 0 {
                    sess.slug = names[sel - 1].clone();
                    slug_changed = true;
                }
                reload = r.add(
                    B::button("")
                        .icon(ui::icon::REFRESH)
                        .enabled(!loading && !staged)
                        .name("Reload your repos from GitHub")
                        .tip("Reload your repos from GitHub"),
                );
            });
            if !archive_only {
                let mut sel = owners.iter().position(|o| *o == sess.owner).unwrap_or(0);
                let shown: Vec<String> = if owners.is_empty() { vec!["Sign in first".into()] } else { owners.clone() };
                d.setting("Push to", "", |r| {
                    if r.combo_enabled("Owner", &shown, &mut sel, !staged && !owners.is_empty()) {
                        sess.owner = owners[sel].clone();
                        owner_changed = true;
                    }
                });
            }
            if let Some(problem) = detect::name_problem(&sess.slug) {
                d.text(t(problem).tone(doc::ERROR).small());
            }
            d.row(|r| {
                if r.tick_enabled(&mut sess.archive_only, "Archive only (already uploaded; nothing is pushed)", !staged)
                    && sess.archive_only
                {
                    // Fill in the version found in the zip, if the user hasn't typed one.
                    if sess.tag.trim().is_empty() || sess.tag_auto {
                        if let Some(v) = &sess.found_version {
                            sess.tag = v.tag.clone();
                            sess.tag_auto = true;
                        }
                    }
                }
            });
            if sess.mode == Mode::New && sess.local_exists && sess.local_is_ours && !sess.archive_only && !staged {
                d.text(muted("This replaces your earlier staging of this project that wasn't pushed. The old copy goes to the Trash."));
            } else if sess.deleted_on_github && !sess.archive_only && !staged {
                let (owner, slug) = (sess.owner.clone(), sess.slug.clone());
                d.banner(doc::WARNING, |d| {
                    d.text(t(format!("This repo was deleted on GitHub: github.com/{owner}/{slug}")).strong());
                    d.text(muted("It isn't an update any more. Create it again, or type another name above."));
                    d.row(|r| {
                        r.tick(&mut sess.replace_local, "Create it again from this zip (the old folder goes to the Trash)");
                    });
                });
            } else if sess.mode == Mode::New && sess.local_exists && !sess.archive_only && !staged {
                d.text(t("A folder with this name already exists in your workspace but isn't on GitHub.").tone(doc::WARNING));
                d.row(|r| {
                    r.tick(&mut sess.replace_local, "Replace the existing folder (moved to the Trash)");
                });
            }
        });
        if self.session.mode == Mode::Update && !self.session.archive_only {
            let last = self.history.last_for(&self.session.slug);
            let tag = self.existing_tags().into_iter().next();
            let mut txt = String::from("Update detected: this goes to the existing repo.");
            if let Some(t) = tag {
                txt.push_str(&format!(" Latest tag {t}."));
            }
            if let Some(l) = last {
                txt.push_str(&format!(" Last pushed {}.", l.when()));
            }
            d.text(t(txt).tone(doc::SUCCESS));
        }
        // The first look at the route loads your repos (at most now and then).
        if !staged && !self.existing_open {
            self.existing_open = true;
            let o = self.session.owner.clone();
            self.refresh_repos(&o, false);
        }
        if reload {
            let o = self.session.owner.clone();
            self.refresh_repos(&o, true);
        }
        if slug_changed || owner_changed {
            self.recompute_mode();
            if owner_changed && !self.session.owner.is_empty() {
                let owner = self.session.owner.clone();
                self.refresh_repos(&owner, true);
            }
        }
    }

    pub(in crate::app) fn details_card(&mut self, d: &mut Doc) {
        let mode = self.session.mode;
        let tags = self.existing_tags();
        let prefix = self.config.tag_prefix.clone();
        let sess = &mut self.session;
        d.card(|d| {
            d.heading("Details");
            if mode == Mode::New {
                d.setting("Description", "", |r| {
                    r.input("Description", &mut sess.description, "optional: what it does, in a line");
                });
                d.setting("Topics", "", |r| {
                    r.input("Topics", &mut sess.topics, "rust, cli, linux");
                });
                let licences = ["none", "MIT", "GPL-3.0"];
                let shown = vec!["None".to_string(), "MIT".to_string(), "GNU GPL v3".to_string()];
                let mut sel = licences.iter().position(|l| *l == sess.license).unwrap_or(0);
                d.setting("License", "", |r| {
                    if r.combo("License", &shown, &mut sel) {
                        sess.license = licences[sel].to_string();
                    }
                });
                let mut vis = usize::from(!sess.private);
                d.setting("Visibility", "", |r| {
                    if r.segmented("Visibility", &["Private", "Public"], &mut vis) {
                        sess.private = vis == 0;
                    }
                });
            }
            let mut new_tag: Option<String> = None;
            let mut chan = usize::from(sess.channel == Channel::Beta);
            let pre = match version::badge(&sess.tag, Channel::Beta) {
                "RC" => "RC",
                "ALPHA" => "Alpha",
                _ => "Beta",
            };
            let from = sess
                .found_version
                .as_ref()
                .filter(|fv| sess.tag.trim() == fv.tag)
                .map(|fv| format!("From {} in the zip", fv.source))
                .unwrap_or_default();
            d.setting("Version", &from, |r| {
                if r.segmented("Release channel", &["Stable", pre], &mut chan) {
                    sess.channel = if chan == 1 { Channel::Beta } else { Channel::Stable };
                }
                r.input_width("Version", &mut sess.tag, "optional, e.g. v0.1.0", 170);
            });
            let (ls, lb) = version::latest(&tags, &prefix);
            let latest = match (&ls, &lb) {
                (None, None) => "No releases on GitHub yet".to_string(),
                (Some(s), None) => format!("Latest on GitHub: {s}"),
                (None, Some(b)) => format!("Latest on GitHub: {b}"),
                (Some(s), Some(b)) => format!("Latest on GitHub: {s} · {b}"),
            };
            // With no release yet there's nothing to count on from: the zip's
            // own version (or what you type) stands.
            let choices: Vec<_> = version::next_choices(&tags, sess.channel, &prefix)
                .into_iter()
                .filter(|(_, tag)| sess.tag.trim() != tag)
                .collect();
            d.text(muted(latest).small());
            if !choices.is_empty() {
                d.row_wrap(|r| {
                    for (what, tag) in &choices {
                        if r.small(&format!("{what}: {tag}")) {
                            new_tag = Some(tag.clone());
                        }
                    }
                });
            }
            if sess.outcome.is_none() {
                if let Some(newer) = version::newer_existing(&sess.tag, &prefix, &tags) {
                    let now = sess.tag.trim().to_string();
                    d.banner(doc::WARNING, |d| {
                        d.text(format!(
                            "{now} counts as older than {newer}, so people on {newer} won't be offered it."
                        ));
                        d.row(|r| {
                            for (_, tag) in choices.iter().take(2) {
                                if r.button(&format!("Use {tag}")) {
                                    new_tag = Some(tag.clone());
                                }
                            }
                        });
                    });
                }
            }
            if let Some(t) = new_tag {
                sess.tag = t;
            }
            if sess.tag != sess.last_tag {
                sess.last_tag = sess.tag.clone();
                if let Some(v) = version::parse_tag(&sess.tag, &prefix) {
                    sess.channel = if v.pre.is_empty() { Channel::Stable } else { Channel::Beta };
                }
                if !sess.commit_edited {
                    sess.commit_msg = version::default_commit_message(mode == Mode::New, &sess.tag);
                }
            }
            d.setting("Commit message", "", |r| {
                if r.input("Commit message", &mut sess.commit_msg, "").changed {
                    sess.commit_edited = true;
                }
            });
            d.setting("After push", "", |r| {
                r.tick(&mut sess.archive_after, "Archive the zip");
                if sess.archive_after {
                    if r.radio(sess.archive_move, "Move") {
                        sess.archive_move = true;
                    }
                    if r.radio(!sess.archive_move, "Copy") {
                        sess.archive_move = false;
                    }
                }
            });
            if sess.outcome.is_some() {
                // Pushed: the tag exists because this push just made it.
                let next = version::suggest(&tags, sess.channel, &prefix);
                d.text(muted(format!("Pushed as {}. The next update would be {next}.", sess.tag)).small());
            } else if let Err(e) = version::validate(&sess.tag, sess.channel, &prefix, &tags) {
                d.text(t(e).tone(doc::ERROR).small());
            }
            if mode == Mode::New && !sess.private {
                d.text(t("Public: anyone can see this repo. Secret-scan hits can't be overridden.").tone(doc::WARNING).small());
            }
        });
    }
}
