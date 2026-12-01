// SPDX-License-Identifier: GPL-3.0-or-later
//! Push several projects at once: one page with a row for each project that's
//! ready, a tick box on each, and one button. The pushes run one after
//! another (git, the GitHub sign-in and GitHub's limits prefer that), each
//! row shows how its push went, and one that fails doesn't stop the rest.
//! The same rules as the single review page: a blocked project can't be
//! ticked, and a new public repo or an older version needs its own tick.

use super::action_bar::review_checks_line;
use super::slots::SlotState;
use super::*;

/// How one row's push is going.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum RowState {
    Waiting,
    Pushing,
    /// Pushed: the repo's page.
    Done(String),
    Failed(String),
}

/// One project on the page.
#[derive(Clone, Debug)]
pub(super) struct BatchRow {
    pub id: u64,
    pub slug: String,
    pub owner: String,
    pub tag: String,
    pub new_repo: bool,
    pub private: bool,
    pub checks: String,
    /// "4 files" for a new repo; "2 files changed" for an update.
    pub size: String,
    /// Why it can't be pushed (it can't be ticked).
    pub blocker: Option<String>,
    /// What needs its own tick first (a public repo, an older version).
    pub caution: Option<String>,
    pub ticked: bool,
    pub ack: bool,
    /// None until "Push" is pressed.
    pub state: Option<RowState>,
}

impl BatchRow {
    /// Ticked, and nothing in the way.
    pub fn will_push(&self) -> bool {
        self.ticked && self.blocker.is_none() && (self.caution.is_none() || self.ack)
    }
}

/// The page's state.
#[derive(Default)]
pub(super) struct Batch {
    pub rows: Vec<BatchRow>,
    pub running: bool,
    /// When the page opened: the button waits half a second, as on the
    /// single review page, so a double-click can't push.
    pub opened: Option<Instant>,
    /// The ready pop-up shows these rows (rather than the Push all page).
    pub in_popup: bool,
    /// The projects the pop-up's rows were made for (made again when the
    /// list of ready projects changes).
    pub popup_ids: Vec<u64>,
    /// When the pushes finished (the pop-up closes itself 5 s later if
    /// they all went through).
    pub finished_at: Option<Instant>,
}

impl Batch {
    pub fn finished(&self) -> bool {
        !self.rows.is_empty()
            && self.rows.iter().all(|r| {
                r.state.is_none()
                    || matches!(r.state, Some(RowState::Done(_) | RowState::Failed(_)))
            })
            && self.rows.iter().any(|r| r.state.is_some())
    }
}

impl App {
    /// The facts for one project's row.
    fn batch_row(&mut self, id: u64) -> Option<BatchRow> {
        self.with_slot(id, |a| {
            let s = &a.session;
            let blocker = a.push_blockers_now().into_iter().next();
            let (older, public_new) = a.review_facts();
            let caution = if public_new {
                Some("New public repo: anyone can see it.".to_string())
            } else {
                older.map(|v| format!("Older than {v}, which is already on GitHub."))
            };
            let checks = s
                .checks
                .as_ref()
                .map(|c| review_checks_line(&c.tests.summary))
                .unwrap_or_else(|| "Not checked".into());
            BatchRow {
                id,
                slug: s.slug.clone(),
                owner: s.owner.clone(),
                tag: s.tag.trim().to_string(),
                new_repo: s.mode == Mode::New,
                private: s.private,
                checks,
                size: match (s.mode, s.stage.as_ref()) {
                    (Mode::Update, Some(st)) => {
                        let n = st.changes.as_ref().map(|c| c.total()).unwrap_or(0);
                        match n {
                            0 => "no files changed".to_string(),
                            1 => "1 file changed".to_string(),
                            n => format!("{n} files changed"),
                        }
                    }
                    (_, Some(st)) => {
                        format!("{} file{}", st.files, if st.files == 1 { "" } else { "s" })
                    }
                    _ => String::new(),
                },
                ticked: blocker.is_none() && caution.is_none(),
                blocker,
                caution,
                ack: false,
                state: None,
            }
        })
    }

    /// Open the page with every project that's ready to push.
    pub(super) fn open_push_all(&mut self) {
        // Pushes running: show them, rather than starting a new list (that
        // threw away the ones still waiting).
        if self.batch.running {
            self.tab = Tab::PushAll;
            self.ready.clear();
            return;
        }
        let ids: Vec<u64> = self
            .slot_views()
            .into_iter()
            // Blocked ones too: their row says why, and can't be ticked.
            .filter(|v| matches!(v.state, SlotState::Ready | SlotState::Blocked(_)))
            .map(|v| v.id)
            .collect();
        let rows = ids
            .into_iter()
            .filter_map(|id| self.batch_row(id))
            .collect();
        self.batch = Batch {
            rows,
            opened: Some(Instant::now()),
            ..Default::default()
        };
        self.ready.clear();
        self.tab = Tab::PushAll;
        self.scroll_top = true;
    }

    /// Rows for the ready pop-up (made again when the ready list changes;
    /// kept while pushing or showing the result).
    pub(super) fn popup_rows(&mut self, ids: &[u64]) {
        // Pushing, or showing how it went: keep the rows.
        if self.batch.running || (self.batch.in_popup && self.batch.finished_at.is_some()) {
            return;
        }
        if self.batch.in_popup && self.batch.popup_ids == ids {
            return;
        }
        let rows = ids.iter().filter_map(|id| self.batch_row(*id)).collect();
        self.batch = Batch {
            rows,
            opened: Some(Instant::now()),
            in_popup: true,
            popup_ids: ids.to_vec(),
            ..Default::default()
        };
    }

    /// Start the pushes.
    pub(super) fn start_push_all(&mut self) {
        for r in &mut self.batch.rows {
            r.state = r.will_push().then_some(RowState::Waiting);
        }
        self.batch.running = true;
        self.pump_batch();
    }

    /// Called every frame: start the next push when the last one finished.
    pub(super) fn pump_batch(&mut self) {
        if !self.batch.running {
            return;
        }
        // The one pushing: finished yet?
        if let Some(i) = self
            .batch
            .rows
            .iter()
            .position(|r| r.state == Some(RowState::Pushing))
        {
            let id = self.batch.rows[i].id;
            let done = self.with_slot(id, |a| {
                if a.busy.is_some() {
                    return None;
                }
                Some(match (&a.session.outcome, &a.error) {
                    (Some(o), _) => RowState::Done(o.url.clone()),
                    (None, Some((f, _))) => RowState::Failed(f.message.clone()),
                    (None, None) => RowState::Failed("The push stopped.".into()),
                })
            });
            match done {
                // Still pushing.
                Some(None) => return,
                Some(Some(st)) => self.batch.rows[i].state = Some(st),
                // Taken out of the list meanwhile.
                None => {
                    self.batch.rows[i].state =
                        Some(RowState::Failed("Removed from the list.".into()))
                }
            }
        }
        // The next one.
        let Some(i) = self
            .batch
            .rows
            .iter()
            .position(|r| r.state == Some(RowState::Waiting))
        else {
            self.batch.running = false;
            self.batch.finished_at = Some(Instant::now());
            let pushed = self
                .batch
                .rows
                .iter()
                .filter(|r| matches!(r.state, Some(RowState::Done(_))))
                .count();
            let failed = self
                .batch
                .rows
                .iter()
                .filter(|r| matches!(r.state, Some(RowState::Failed(_))))
                .count();
            // The pop-up shows how it went itself.
            if !self.batch.in_popup {
                self.toast(&match failed {
                    0 => format!(
                        "Pushed {pushed} project{}.",
                        if pushed == 1 { "" } else { "s" }
                    ),
                    _ => format!("Pushed {pushed}; {failed} didn't push."),
                });
            }
            return;
        };
        let id = self.batch.rows[i].id;
        // Ready a moment ago; if something changed (a blocker), say so.
        let blocker = self.with_slot(id, |a| a.push_blockers_now().into_iter().next());
        match blocker {
            None => {
                self.batch.rows[i].state = Some(RowState::Failed("Removed from the list.".into()))
            }
            Some(Some(b)) => {
                self.batch.rows[i].state = Some(RowState::Failed(format!("Blocked: {b}")))
            }
            Some(None) => {
                self.batch.rows[i].state = Some(RowState::Pushing);
                self.with_slot(id, |a| {
                    a.error = None;
                    a.push();
                });
            }
        }
        if self.batch.rows[i].state != Some(RowState::Pushing) {
            // Straight on to the next one.
            self.pump_batch();
        }
    }

    /// The page.
    pub(super) fn push_all_screen(&mut self, ui: &mut egui::Ui) {
        if self.batch.rows.len() == 1 {
            ui::title(ui, "Push a project", "Check it over, then push it.");
        } else {
            ui::title(
                ui,
                "Push several projects",
                "Each is pushed in turn. One that doesn't push doesn't stop the others.",
            );
        }
        ui.add_space(8.0);
        if self.batch.rows.is_empty() {
            ui::card(ui, |ui| {
                ui.label(ui::muted("Nothing is ready to push right now."));
            });
            return;
        }
        if let Some(id) = self.batch_rows_ui(ui) {
            self.select_slot(id);
            self.open_review();
        }
    }

    /// The rows, on the Push all page and in the ready pop-up alike: a tick
    /// box each, what will happen, the checks, any blocker or extra tick,
    /// and how its push is going. Returns a project whose "Full review…"
    /// was clicked.
    pub(super) fn batch_rows_ui(&mut self, ui: &mut egui::Ui) -> Option<u64> {
        let started = self.batch.rows.iter().any(|r| r.state.is_some());
        let mut review: Option<u64> = None;
        for r in &mut self.batch.rows {
            let active = r.state == Some(RowState::Pushing);
            ui::card_active(ui, active, |ui| {
                ui.horizontal(|ui| {
                    // Once pushing starts the tick box has done its job (greyed
                    // out it looked like an empty square).
                    let can = r.blocker.is_none() && !started;
                    if !started {
                        ui.add_enabled_ui(can, |ui| {
                            let t = ui::named(
                                ui::tick(ui, &mut r.ticked, ""),
                                &format!("Push {}", r.slug),
                            );
                            // Unticking the row takes back its "yes" too.
                            if t.changed() && !r.ticked {
                                r.ack = false;
                            }
                        });
                    }
                    ui.label(ui::semibold(&r.slug, ui::HEADING));
                    if !r.tag.is_empty() {
                        ui.label(ui::mono(&r.tag).size(ui::SMALL).color(MUTED()));
                    }
                    if !started {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui::named(
                                ui::small_btn(ui, "Full review…"),
                                &format!("Review {}", r.slug),
                            )
                            .on_hover_text(
                                "Open this one's review page (to change its version or details)",
                            )
                            .clicked()
                            {
                                review = Some(r.id);
                            }
                        });
                    }
                });
                let what = match (r.new_repo, r.private) {
                    (true, true) => "New repo · private",
                    (true, false) => "New repo · public",
                    (false, _) => "Update",
                };
                ui.label(
                    ui::muted(format!(
                        "github.com/{}/{} · {what} · {}",
                        r.owner, r.slug, r.size
                    ))
                    .size(ui::SMALL),
                );
                let (icon, color) = if r.checks.starts_with("Skipped") {
                    (ui::icon::INFO, MUTED())
                } else {
                    (ui::icon::CIRCLE_CHECK, SUCCESS())
                };
                ui.label(
                    RichText::new(format!("{icon} {}", r.checks))
                        .color(color)
                        .size(ui::SMALL),
                );
                if let Some(b) = &r.blocker {
                    ui.label(RichText::new(format!("Blocked: {b}")).color(WARNING()));
                } else if let Some(c) = &r.caution {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(c).color(WARNING()));
                        ui.add_enabled_ui(!started, |ui| {
                            let text = if r.new_repo && !r.private {
                                "Push it as a public repo"
                            } else {
                                "Push it anyway"
                            };
                            let a = ui::named(
                                ui::tick(ui, &mut r.ack, text),
                                &format!("{text}: {}", r.slug),
                            );
                            // Saying yes to it means pushing it.
                            if a.changed() && r.ack {
                                r.ticked = true;
                            }
                        });
                    });
                }
                match &r.state {
                    None if started => {
                        ui.label(ui::muted("Not pushed (not ticked)."));
                    }
                    None => {}
                    Some(RowState::Waiting) => {
                        ui.label(ui::muted("Waiting its turn"));
                    }
                    Some(RowState::Pushing) => {
                        ui.horizontal(|ui| {
                            ui::spinner(ui);
                            ui.label("Pushing…");
                        });
                    }
                    Some(RowState::Done(url)) => {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{} Pushed", ui::icon::CHECK))
                                    .color(SUCCESS()),
                            );
                            if ui.link("View on GitHub").clicked() {
                                let _ = proc::xdg_open(url);
                            }
                        });
                    }
                    Some(RowState::Failed(why)) => {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("{} Didn't push: {why}", ui::icon::CIRCLE_X))
                                    .color(ERROR()),
                            )
                            .wrap(),
                        );
                    }
                }
            });
            ui.add_space(8.0);
        }
        review
    }

    /// The page's bottom bar: Back, and one button that says how many.
    pub(super) fn push_all_bar(&mut self, root: &mut egui::Ui) {
        egui::Panel::bottom("push_all_actions")
            .frame(
                egui::Frame::new()
                    .fill(ui::CARD())
                    .inner_margin(egui::Margin::symmetric(16, 12))
                    .stroke(egui::Stroke::new(1.0_f32, BORDER())),
            )
            .show(root, |ui| {
                let n = self.batch.rows.iter().filter(|r| r.will_push()).count();
                let running = self.batch.running;
                let finished = self.batch.finished();
                let armed = self
                    .batch
                    .opened
                    .map(|t| t.elapsed() >= Duration::from_millis(500))
                    .unwrap_or(true);
                if let (false, Some(t)) = (armed, self.batch.opened) {
                    ui.ctx().request_repaint_after(
                        Duration::from_millis(500).saturating_sub(t.elapsed()),
                    );
                }
                let mut back = false;
                let mut go = false;
                ui.horizontal(|ui| {
                    if running {
                        let done = self
                            .batch
                            .rows
                            .iter()
                            .filter(|r| {
                                matches!(r.state, Some(RowState::Done(_) | RowState::Failed(_)))
                            })
                            .count();
                        let total = self.batch.rows.iter().filter(|r| r.state.is_some()).count();
                        ui.label(format!("Pushing {} of {total}…", (done + 1).min(total)));
                    } else if finished {
                        ui.label(ui::muted(
                            "Done. Each project's GitHub build shows in its row in the list.",
                        ));
                    } else {
                        ui.label(ui::muted("Ctrl+Enter pushes · Esc goes back"));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !running && !finished {
                            let label =
                                format!("Push {n} project{}", if n == 1 { "" } else { "s" });
                            go =
                                ui::primary_glow(ui, &label, n > 0 && armed && self.busy.is_none())
                                    .clicked();
                        }
                        let back_label = if finished { "Back to Stage" } else { "Back" };
                        back = ui::button(ui, "", back_label).clicked();
                    });
                });
                // Keys: the same as the single review page.
                if !running && !finished && n > 0 && armed {
                    go |= ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Enter));
                }
                if !running {
                    back |=
                        ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                }
                if go {
                    self.start_push_all();
                }
                if back {
                    self.tab = Tab::Stage;
                    self.batch = Batch::default();
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ticked: bool, blocker: Option<&str>, caution: Option<&str>, ack: bool) -> BatchRow {
        BatchRow {
            id: 1,
            slug: "a".into(),
            owner: "o".into(),
            tag: "v1.0.0".into(),
            new_repo: true,
            private: true,
            checks: "Passed".into(),
            size: "3 files".into(),
            blocker: blocker.map(Into::into),
            caution: caution.map(Into::into),
            ticked,
            ack,
            state: None,
        }
    }

    #[test]
    fn only_ticked_rows_with_nothing_in_the_way_push() {
        assert!(row(true, None, None, false).will_push());
        assert!(!row(false, None, None, false).will_push(), "not ticked");
        assert!(
            !row(true, Some("tag exists"), None, false).will_push(),
            "blocked"
        );
        assert!(
            !row(true, None, Some("public"), false).will_push(),
            "needs its own tick"
        );
        assert!(row(true, None, Some("public"), true).will_push());
    }
}
