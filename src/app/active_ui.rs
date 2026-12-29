// SPDX-License-Identifier: GPL-3.0-or-later
//! The screens for several projects at once: the list under Stage in the
//! sidebar, Everything going on, the "Ready to push" pop-up and corner
//! notice, the newer-zip question, closing with work running, and what the
//! taskbar and window title show.
use super::slots::{SlotState, SlotView};
use super::*;

/// The sidebar shows this many rows; the rest are under "See all".
const ROWS: usize = 5;

impl App {
    /// The projects in the list, under Stage in the sidebar.
    pub(super) fn active_list(&mut self, d: &mut Doc) {
        let rows = self.slot_views();
        if rows.is_empty() {
            return;
        }
        let mut pick: Option<u64> = None;
        let mut all = false;
        for v in rows.iter().take(ROWS) {
            let on = v.current && self.tab == Tab::Stage;
            if d.slot(
                v.state.light(),
                v.state.tone(),
                &v.slug,
                &v.state.words(),
                on,
                |_| {},
            ) {
                pick = Some(v.id);
            }
        }
        if rows.len() > ROWS || rows.len() > 1 {
            // The ones not shown here may need you.
            let hidden = rows
                .iter()
                .skip(ROWS)
                .filter(|v| v.state.needs_you())
                .count();
            let label = if hidden > 0 {
                format!(
                    "See all {} · {hidden} need{} you",
                    rows.len(),
                    if hidden == 1 { "s" } else { "" }
                )
            } else if rows.len() > ROWS {
                format!("See all {}", rows.len())
            } else {
                "Everything going on".to_string()
            };
            d.row(|r| {
                all = r.link(&label);
                r.icon(ui::icon::CHEVRON, doc::ACCENT);
                r.fill();
            });
        }
        d.space(4.0);
        if let Some(id) = pick {
            self.select_slot(id);
        }
        if all {
            self.tab = Tab::Overview;
            self.scroll_top = true;
        }
    }

    /// Everything going on: a card for each project in the list.
    pub(super) fn overview_screen(&mut self, d: &mut Doc) {
        let rows = self.slot_views();
        let count = |f: &dyn Fn(&SlotState) -> bool| rows.iter().filter(|v| f(&v.state)).count();
        let checking = count(&|s| matches!(s, SlotState::Working { .. } | SlotState::Waiting));
        let building = count(&|s| matches!(s, SlotState::Building { .. }));
        let needs = count(&|s| s.needs_you());
        let done = count(&|s| matches!(s, SlotState::Done));
        // Only the counts that aren't zero.
        let mut parts = vec![util::count(rows.len(), "project")];
        for (n, what) in [
            (checking, "checking".to_string()),
            (building, "building on GitHub".to_string()),
            (
                needs,
                format!("need{} you", if needs == 1 { "s" } else { "" }),
            ),
            (done, "done".to_string()),
        ] {
            if n > 0 {
                parts.push(format!("{n} {what}"));
            }
        }
        d.title("Everything going on", &parts.join(" · "));
        let ready_n = rows.iter().filter(|v| v.state == SlotState::Ready).count();
        let (mut push_all, mut add) = (false, false);
        d.row(|r| {
            if ready_n > 1 {
                push_all = r.primary(&format!("Push all ready ({ready_n})…"), true);
            }
            add = r.button_icon(ui::icon::PLUS, "Add another zip…");
        });
        d.space(8.0);
        if rows.is_empty() {
            d.card(|d| {
                d.text(muted(
                    "Nothing going on. Add a zip, or drop several onto the window: each gets its own row.",
                ));
            });
        }
        let mut open: Option<u64> = None;
        let mut remove: Option<u64> = None;
        let mut cancel: Option<u64> = None;
        let mut check: Option<u64> = None;
        for v in &rows {
            d.card_active(v.state.needs_you(), |d| {
                d.row(|r| {
                    r.orb(v.state.light());
                    r.text(t(&v.slug).heading().elide());
                    if !v.tag.is_empty() {
                        r.text(t(&v.tag).mono().small().muted());
                    }
                    r.fill();
                });
                d.text(t(v.state.words()).tone(v.state.tone()));
                if let SlotState::Building {
                    fraction: Some(f), ..
                } = v.state
                {
                    d.row(|r| r.progress(f, 400));
                }
                d.row(|r| {
                    // The card's next step first, in green when it's waiting on you.
                    match v.state {
                        SlotState::Loaded | SlotState::Stopped => {
                            // Always clickable: another project being busy
                            // only means this one waits its turn.
                            if r.add(
                                B::primary("Stage & check")
                                    .name(format!("Stage and check {}", v.slug)),
                            ) {
                                check = Some(v.id);
                            }
                        }
                        SlotState::Ready => {
                            if r.add(
                                B::primary("Review & push…")
                                    .name(format!("Review and push {}", v.slug)),
                            ) {
                                open = Some(v.id);
                            }
                        }
                        SlotState::ChecksFailed
                        | SlotState::SecretFound
                        | SlotState::BuildFailed
                            if r.button_icon(
                                ui::icon::SEARCH,
                                if v.state == SlotState::SecretFound {
                                    "See what was found"
                                } else {
                                    "See what failed"
                                },
                            ) =>
                        {
                            open = Some(v.id);
                        }
                        _ => {}
                    }
                    if !matches!(
                        v.state,
                        SlotState::Ready
                            | SlotState::ChecksFailed
                            | SlotState::SecretFound
                            | SlotState::BuildFailed
                    ) && r.button("Open")
                    {
                        open = Some(v.id);
                    }
                    match v.state {
                        SlotState::Working { .. } | SlotState::Waiting => {
                            if r.button("Cancel") {
                                cancel = Some(v.id);
                            }
                        }
                        _ => {
                            let words = if v.finished {
                                "Done, remove from list"
                            } else {
                                "Remove from list"
                            };
                            if r.button(words) {
                                remove = Some(v.id);
                            }
                        }
                    }
                });
            });
        }
        if add {
            self.pick_zip();
        }
        if let Some(id) = open {
            let ready = rows
                .iter()
                .any(|v| v.id == id && v.state == SlotState::Ready);
            self.select_slot(id);
            if ready {
                self.open_review();
            }
        }
        if push_all {
            self.open_push_all();
            return;
        }
        if let Some(id) = check {
            self.select_slot(id);
            self.stage();
        }
        if let Some(id) = cancel {
            self.with_slot(id, |a| a.cancel_current());
        }
        if let Some(id) = remove {
            self.remove_slot(id);
        }
    }

    /// Stop what's running for the project on screen, or take it out of line.
    pub(super) fn cancel_current(&mut self) {
        if self.session.queued.is_some() {
            self.unqueue_current();
        } else {
            self.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Open the review page for the project on screen.
    pub(super) fn open_review(&mut self) {
        self.tab = Tab::Stage;
        self.session.confirm = true;
        self.session.confirm_at = Some(Instant::now());
        self.session.public_ack = false;
        self.session.older_ack = false;
    }

    /// "Ready to push": a pop-up you can push from, or a corner notice while
    /// you're typing so it doesn't interrupt you. It has the Push all page's
    /// rows (a tick box each, the same rules), a Push button, each row's
    /// progress, and closes itself 5 seconds after everything went through.
    pub(super) fn ready_window(&mut self, m: &mut Pop) {
        // Projects no longer ready (pushed, removed, failed) drop out. One
        // still finishing its job stays: the checks' result arrives a moment
        // before the job ends, and a frame drawn in between used to lose the
        // pop-up.
        let views = self.slot_views();
        // Blocked ones stay too: their row says why (Push all lists them).
        self.ready.retain(|id| {
            views.iter().any(|v| {
                v.id == *id
                    && matches!(
                        v.state,
                        SlotState::Ready | SlotState::Working { .. } | SlotState::Blocked(_)
                    )
            })
        });
        // Every one left is blocked: nothing to push here, so the pop-up
        // closes; each project's row in the list says why.
        let pushing =
            self.batch.in_popup && (self.batch.running || self.batch.finished_at.is_some());
        if !pushing
            && !self.ready.is_empty()
            && self.ready.iter().all(|id| {
                views
                    .iter()
                    .any(|v| v.id == *id && matches!(v.state, SlotState::Blocked(_)))
            })
        {
            self.ready.clear();
        }
        // The one you're reviewing already doesn't need telling.
        if self.session.confirm {
            let me = self.slot_id;
            self.ready.retain(|id| *id != me);
        }
        if self.palette.is_some() || self.tour_step.is_some() || m.is_claimed() {
            return;
        }
        // Pushing from the pop-up, or showing how it went: that comes first.
        let pushing_here =
            self.batch.in_popup && (self.batch.running || self.batch.finished_at.is_some());
        if !pushing_here {
            if self.ready.is_empty() {
                return;
            }
            let mut list: Vec<SlotView> = self
                .ready
                .iter()
                .filter_map(|id| {
                    views
                        .iter()
                        .find(|v| {
                            v.id == *id
                                && matches!(v.state, SlotState::Ready | SlotState::Blocked(_))
                        })
                        .cloned()
                })
                .collect();
            if list.is_empty() {
                return;
            }
            if self.input.typing {
                self.ready_notice(&list);
                return;
            }
            // The new ones first, then any other project that's ready (one
            // you said Later to before).
            for v in views.iter().filter(|v| v.state == SlotState::Ready) {
                if !list.iter().any(|l| l.id == v.id) {
                    list.push(v.clone());
                }
            }
            let ids: Vec<u64> = list.iter().map(|v| v.id).collect();
            self.popup_rows(&ids);
        }
        let started = self.batch.rows.iter().any(|r| r.state.is_some());
        let running = self.batch.running;
        let states: Vec<push_all::RowState> = self
            .batch
            .rows
            .iter()
            .filter_map(|r| r.state.clone())
            .collect();
        let all_ok = !states.is_empty()
            && states
                .iter()
                .all(|s| matches!(s, push_all::RowState::Done(_)));
        let failed = states
            .iter()
            .filter(|s| matches!(s, push_all::RowState::Failed(_)))
            .count();
        let in_turn = states.len();
        let finished_n = states
            .iter()
            .filter(|s| {
                matches!(
                    s,
                    push_all::RowState::Done(_) | push_all::RowState::Failed(_)
                )
            })
            .count();
        // Everything went through: close by itself, with a countdown.
        let closes_in = match (self.batch.finished_at, all_ok) {
            (Some(t), true) => {
                let left = Duration::from_secs(5).saturating_sub(t.elapsed());
                if left.is_zero() {
                    self.close_ready_popup();
                    return;
                }
                self.repaint_after(Duration::from_millis(250));
                Some(left.as_secs_f32().ceil() as u64)
            }
            _ => None,
        };
        let n = self.batch.rows.iter().filter(|r| r.will_push()).count();
        let armed = self
            .batch
            .opened
            .map(|t| t.elapsed() >= Duration::from_millis(500))
            .unwrap_or(true);
        if let (false, Some(t)) = (armed, self.batch.opened) {
            self.repaint_after(Duration::from_millis(500).saturating_sub(t.elapsed()));
        }
        let rows = self.batch.rows.len();
        let title = if running {
            "Pushing to GitHub…".to_string()
        } else if started && all_ok {
            "Pushed".to_string()
        } else if started {
            format!("{} pushed, {failed} didn't", in_turn - failed)
        } else if rows == 1 {
            "Ready to push".to_string()
        } else {
            format!("{rows} projects are ready to push")
        };
        m.claim(&title, 560.0, "ready");
        let closed = m.closed("ready");
        let (mut go, mut later, mut close) = (false, false, false);
        // This project has a job GitHub runs in a container: offer to run it
        // here before pushing (the pop-up is where most pushes start).
        let container_jobs = if !started && self.ready.contains(&self.slot_id) {
            self.session
                .checks
                .as_ref()
                .map(|c| super::stage::container_only_jobs(&c.tests.tail))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut run_here = false;
        let d = &mut m.d;
        if !started {
            let others = self.work_running();
            d.row(|r| {
                r.picture("seal", 40, "Checks passed");
                r.text(muted(if others.is_empty() {
                    "The checks passed. Push from here, or open the full review first.".to_string()
                } else {
                    format!(
                        "The checks passed. {} keeps going meanwhile.",
                        others.join(", ")
                    )
                }));
            });
        }
        d.space(8.0);
        let review = self.batch_rows_ui(d);
        d.space(4.0);
        if !container_jobs.is_empty() {
            let what = match container_jobs.as_slice() {
                [one] => format!("\"{one}\" runs only on GitHub (in a container)."),
                many => format!("{} jobs run only on GitHub (in containers).", many.len()),
            };
            d.inset(|d| {
                d.row(|r| {
                    r.icon(ui::icon::INFO, doc::INFO);
                    r.text(muted(what).small());
                    r.fill();
                    run_here = r.add(
                        B::small("Run it here first")
                            .icon(ui::icon::PLAY)
                            .name("Run the container jobs here first"),
                    );
                });
            });
            d.space(4.0);
        }
        let dont = &mut self.ready_dont_show;
        d.row(|r| {
            if running && in_turn > 1 {
                r.spinner();
                r.text(format!(
                    "Pushing {} of {in_turn}…",
                    (finished_n + 1).min(in_turn)
                ));
            } else if let Some(secs) = closes_in {
                r.muted(format!("This window will close in {secs}…"));
            } else if !started {
                // On the buttons' line, at the other end: one tidy row.
                r.switch(dont, "Don't show this; the list is enough");
            }
            r.fill();
            if !started {
                later = r.button("Later");
                let label = if rows == 1 {
                    "Push to GitHub".to_string()
                } else {
                    format!("Push {}", util::count(n, "project"))
                };
                go = r.add(B::primary(&label).enabled(n > 0 && armed).glow(true));
            } else if !running {
                close = r.button("Close");
            }
        });
        // Ctrl+Enter pushes, as on the review page.
        if !started && n > 0 && armed && self.key(crate::gui::keys::ENTER, true) {
            go = true;
        }
        if go {
            self.ready.clear();
            self.start_push_all();
            return;
        }
        if run_here {
            self.close_ready_popup();
            self.run_containers_here(container_jobs);
            return;
        }
        if closed {
            if running {
                // Pushes carry on; Ctrl+K › Push all ready projects shows them.
                self.batch.in_popup = false;
                self.toast("Still pushing. Ctrl+K › Push all ready projects shows how it's going.");
                return;
            }
            if started {
                close = true;
            } else {
                later = true;
            }
        }
        if close {
            self.close_ready_popup();
            return;
        }
        if later || review.is_some() {
            if self.ready_dont_show {
                self.config.ready_popup = false;
                self.ready_dont_show = false;
            }
            self.ready.clear();
            self.batch = push_all::Batch::default();
        }
        if let Some(id) = review {
            self.select_slot(id);
            self.open_review();
        }
    }

    /// Close the pop-up after its pushes.
    fn close_ready_popup(&mut self) {
        self.ready.clear();
        self.batch = push_all::Batch::default();
    }

    /// A small notice in the corner (you're typing: no pop-up over your work).
    fn ready_notice(&mut self, list: &[SlotView]) {
        let names: Vec<&str> = list.iter().map(|v| v.slug.as_str()).collect();
        let first = list.first().map(|v| v.id);
        let mut ev = std::mem::take(&mut self.notice_events);
        let mut d = Doc::new("notice", &mut ev, 320.0);
        let (mut open, mut close) = (false, false);
        d.card_active(true, |d| {
            d.row(|r| {
                r.icon(ui::icon::CIRCLE_CHECK, doc::ACCENT);
                r.text(t(format!("{} ready to push", names.join(", "))).strong());
            });
            d.row(|r| {
                open = r.small("Review");
                close = r.small("Later");
            });
        });
        self.notice = d.into_rows();
        self.notice_events = ev;
        if close {
            self.ready.clear();
        }
        if open {
            if let Some(id) = first {
                self.ready.clear();
                self.select_slot(id);
                self.open_review();
            }
        }
    }

    /// "A newer zip of cachyplay is already in the list".
    pub(super) fn replace_window(&mut self, m: &mut Pop) {
        let Some((id, s)) = self.replace_ask.as_ref() else {
            return;
        };
        let (id, slug) = (*id, s.slug.clone());
        let busy = self
            .slot_views()
            .into_iter()
            .find(|v| v.id == id)
            .is_some_and(|v| matches!(v.state, SlotState::Working { .. } | SlotState::Waiting));
        if !m.claim(&format!("{slug} is already in the list"), 460.0, "replace") {
            return;
        }
        let mut choice: Option<bool> = None;
        if m.closed("replace") {
            choice = Some(false);
        }
        let d = &mut m.d;
        d.text(if busy {
            "Replace it with the zip you just chose? Its checks stop, and the new zip takes its place."
        } else {
            "Replace it with the zip you just chose, or keep both?"
        });
        d.space(8.0);
        d.row(|r| {
            r.fill();
            if r.button("Keep both") {
                choice = Some(false);
            }
            if r.primary("Replace", true) {
                choice = Some(true);
            }
        });
        if let Some(replace) = choice {
            let (id, s) = self.replace_ask.take().unwrap();
            if replace {
                self.replace_slot(id, *s);
            } else {
                self.add_slot(*s);
            }
            self.zip_placed();
        }
    }

    /// The window's close button: with work running, ask first. GitHub builds
    /// don't count: they keep going and are followed again next time.
    pub(super) fn close_requested(&mut self) {
        if self.quit_ok || self.work_running().is_empty() {
            self.quit_ok = true;
            self.save_config();
            self.cmds.push(WindowCmd::Close);
        } else {
            self.quit_ask = true;
        }
    }

    /// Closing while projects are being checked or pushed: ask first.
    pub(super) fn quit_window(&mut self, m: &mut Pop) {
        // The system asked (restart, shutdown, logout): close without asking,
        // and say in the log what was cut off.
        if crate::shutdown::asked() && !self.quit_ok {
            self.quit_ok = true;
            let running = self.work_running();
            if running.is_empty() {
                self.log.info(
                    "app",
                    "Closing: the system asked (restart, shutdown or logout)",
                );
            } else {
                self.log.warn(
                    "app",
                    &format!(
                        "Stopped by the system (restart, shutdown or logout) while running: {}",
                        running.join(", ")
                    ),
                );
            }
            self.save_config();
            self.cmds.push(WindowCmd::Close);
        }
        if !self.quit_ask {
            return;
        }
        let work = self.work_running();
        if work.is_empty() {
            self.quit_ask = false;
            return;
        }
        if !m.claim("Close StowLock with work still running?", 460.0, "quit") {
            return;
        }
        let mut stay = m.closed("quit");
        let mut quit = false;
        let d = &mut m.d;
        d.text(format!(
            "{} {} still going. Closing stops {}. GitHub builds keep going, and StowLock follows them again when you open it.",
            work.join(", "),
            if work.len() == 1 { "is" } else { "are" },
            if work.len() == 1 { "it" } else { "them" }
        ));
        d.space(8.0);
        d.row(|r| {
            r.fill();
            quit = r.add(B::danger("Close anyway"));
            stay |= r.primary("Keep working", true);
        });
        if stay {
            self.quit_ask = false;
        }
        if quit {
            self.quit_ask = false;
            self.quit_ok = true;
            self.cancel.store(true, Ordering::Relaxed);
            for s in &self.parked {
                s.cancel.store(true, Ordering::Relaxed);
            }
            self.save_config();
            self.cmds.push(WindowCmd::Close);
        }
    }

    /// The window title: what's going on, so you can see it from another app
    /// ("StowLock: 1 checking, 1 building").
    pub(super) fn window_title(&self) -> String {
        let rows = self.slot_views();
        let checking = rows
            .iter()
            .filter(|v| matches!(v.state, SlotState::Working { .. } | SlotState::Waiting))
            .count();
        let building = rows
            .iter()
            .filter(|v| matches!(v.state, SlotState::Building { .. }))
            .count();
        let ready = rows.iter().filter(|v| v.state == SlotState::Ready).count();
        let mut parts = Vec::new();
        if checking > 0 {
            parts.push(format!("{checking} checking"));
        }
        if building > 0 {
            parts.push(format!("{building} building"));
        }
        if ready > 0 {
            parts.push(format!("{ready} ready"));
        }
        if parts.is_empty() {
            "StowLock".to_string()
        } else {
            format!("StowLock: {}", parts.join(", "))
        }
    }

    /// The taskbar icon's count and progress (KDE shows them on the icon).
    pub(super) fn show_progress_outside(&mut self) {
        let rows = self.slot_views();
        let checking = rows
            .iter()
            .filter(|v| matches!(v.state, SlotState::Working { .. } | SlotState::Waiting))
            .count();
        let building: Vec<f32> = rows
            .iter()
            .filter_map(|v| match v.state {
                SlotState::Building { fraction, .. } => Some(fraction.unwrap_or(0.0)),
                _ => None,
            })
            .collect();
        let ready = rows.iter().filter(|v| v.state == SlotState::Ready).count();
        // Progress: the furthest-behind build (or none).
        let progress = building
            .iter()
            .cloned()
            .fold(None, |m: Option<f32>, f| Some(m.map_or(f, |m| m.min(f))));
        let count = checking + building.len() + ready;
        let key = format!(
            "{}|{count}|{:.2}",
            self.window_title(),
            progress.unwrap_or(-1.0)
        );
        if key == self.taskbar {
            return;
        }
        self.taskbar = key;
        std::thread::spawn(move || proc::taskbar_progress(count, progress));
    }
}
