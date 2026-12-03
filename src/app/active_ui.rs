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
    pub(super) fn active_list(&mut self, ui: &mut egui::Ui, compact: bool) {
        let rows = self.slot_rows();
        if rows.is_empty() || compact {
            return;
        }
        let mut pick: Option<u64> = None;
        let mut all = false;
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for v in rows.iter().take(ROWS) {
                    if self.active_row(ui, v).clicked() {
                        pick = Some(v.id);
                    }
                }
                if rows.len() > ROWS || rows.len() > 1 {
                    let label = if rows.len() > ROWS {
                        format!("See all {}", rows.len())
                    } else {
                        "Everything going on".to_string()
                    };
                    // A link while elsewhere; lit like a row while you're on it.
                    let on = self.tab == Tab::Overview;
                    let text = if on {
                        ui::semibold(format!("{label}  {}", ui::icon::CHEVRON), ui::SMALL)
                            .color(ACCENT())
                    } else {
                        RichText::new(format!("{label}  {}", ui::icon::CHEVRON))
                            .size(ui::SMALL)
                            .color(ACCENT())
                    };
                    let b = egui::Button::new(text)
                        .fill(if on {
                            ui::ACCENT_SOFT()
                        } else {
                            egui::Color32::TRANSPARENT
                        })
                        .stroke(egui::Stroke::NONE)
                        .min_size(egui::vec2(ui.available_width(), 28.0));
                    if ui::named(ui.add(b), &label)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        all = true;
                    }
                }
            });
        });
        ui.add_space(4.0);
        if let Some(id) = pick {
            self.select_slot(id);
        }
        if all {
            self.tab = Tab::Overview;
            self.scroll_top = true;
        }
    }

    /// One row: status mark, name, and where it is.
    fn active_row(&self, ui: &mut egui::Ui, v: &SlotView) -> egui::Response {
        let on = v.current && self.tab == Tab::Stage;
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 40.0), egui::Sense::click());
        let p = ui.painter_at(rect);
        let fill = if on {
            ui::ACCENT_SOFT()
        } else if resp.hovered() {
            ui::CONTROL()
        } else {
            egui::Color32::TRANSPARENT
        };
        p.rect_filled(rect, egui::CornerRadius::same(8), fill);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(egui::vec2(8.0, 4.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        ui::mark(&mut child, v.state.mark(), v.state.color());
        child.add_space(6.0);
        child.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add(
                egui::Label::new(ui::semibold(&v.slug, ui::SMALL).color(TEXT()))
                    .truncate()
                    .selectable(false),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(v.state.words())
                        .size(ui::SMALL)
                        .color(v.state.color()),
                )
                .truncate()
                .selectable(false),
            );
        });
        let name = format!("{}: {}", v.slug, v.state.words());
        resp.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// Everything going on: a card for each project in the list.
    pub(super) fn overview_screen(&mut self, ui: &mut egui::Ui) {
        let rows = self.slot_rows();
        let count = |f: &dyn Fn(&SlotState) -> bool| rows.iter().filter(|v| f(&v.state)).count();
        let checking = count(&|s| matches!(s, SlotState::Working { .. } | SlotState::Waiting));
        let building = count(&|s| matches!(s, SlotState::Building { .. }));
        let needs = count(&|s| s.needs_you());
        let done = count(&|s| matches!(s, SlotState::Done));
        let mut add = false;
        {
            // Only the counts that aren't zero.
            let mut parts = vec![format!(
                "{} project{}",
                rows.len(),
                if rows.len() == 1 { "" } else { "s" }
            )];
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
            ui::title(ui, "Everything going on", &parts.join(" · "));
        }
        let ready_n = rows.iter().filter(|v| v.state == SlotState::Ready).count();
        let mut push_all = false;
        ui.horizontal_wrapped(|ui| {
            if ready_n > 1 {
                push_all = ui::primary(ui, &format!("Push all ready ({ready_n})…"), true).clicked();
            }
            add = ui::button(ui, ui::icon::PLUS, "Add another zip…").clicked();
        });
        ui.add_space(8.0);
        if rows.is_empty() {
            ui::card(ui, |ui| {
                ui.label(ui::muted(
                    "Nothing going on. Add a zip, or drop several onto the window: each gets its own row.",
                ));
            });
        }
        let mut open: Option<u64> = None;
        let mut remove: Option<u64> = None;
        let mut cancel: Option<u64> = None;
        let mut check: Option<u64> = None;
        let cols = if ui.available_width() > 860.0 { 2 } else { 1 };
        let cw = (ui.available_width() - 12.0 * (cols as f32 - 1.0)) / cols as f32;
        egui::Grid::new("overview")
            .num_columns(cols)
            .spacing([12.0, 12.0])
            .min_col_width(cw)
            .max_col_width(cw)
            .show(ui, |ui| {
                for (i, v) in rows.iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.set_width(cw);
                        ui::card_active(ui, v.state.needs_you(), |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui::mark(ui, v.state.mark(), v.state.color());
                                ui.add(
                                    egui::Label::new(ui::semibold(&v.slug, ui::HEADING)).truncate(),
                                );
                                if !v.tag.is_empty() {
                                    ui.label(ui::mono(&v.tag).size(ui::SMALL).color(MUTED()));
                                }
                            });
                            ui.label(RichText::new(v.state.words()).color(v.state.color()));
                            if let SlotState::Building {
                                fraction: Some(f), ..
                            } = v.state
                            {
                                ui.add(egui::ProgressBar::new(f).desired_height(6.0));
                            }
                            ui.horizontal_wrapped(|ui| {
                                // The card's next step first, in green when it's
                                // waiting on you.
                                match v.state {
                                    SlotState::Loaded | SlotState::Stopped => {
                                        // Always clickable: another project being
                                        // busy only means this one waits its turn.
                                        let b = ui::primary(ui, "Stage & check", true);
                                        if ui::named(b, &format!("Stage and check {}", v.slug))
                                            .clicked()
                                        {
                                            check = Some(v.id);
                                        }
                                    }
                                    SlotState::Ready => {
                                        let b = ui::primary(ui, "Review & push…", true);
                                        if ui::named(b, &format!("Review and push {}", v.slug))
                                            .clicked()
                                        {
                                            open = Some(v.id);
                                        }
                                    }
                                    SlotState::ChecksFailed | SlotState::BuildFailed => {
                                        let b = ui::button(ui, ui::icon::SEARCH, "See what failed");
                                        if b.clicked() {
                                            open = Some(v.id);
                                        }
                                    }
                                    _ => {}
                                }
                                if !matches!(
                                    v.state,
                                    SlotState::Ready
                                        | SlotState::ChecksFailed
                                        | SlotState::BuildFailed
                                ) && ui::button(ui, "", "Open").clicked()
                                {
                                    open = Some(v.id);
                                }
                                match v.state {
                                    SlotState::Working { .. } | SlotState::Waiting => {
                                        if ui::button(ui, "", "Cancel").clicked() {
                                            cancel = Some(v.id);
                                        }
                                    }
                                    _ => {
                                        let words = if v.finished {
                                            "Done, remove from list"
                                        } else {
                                            "Remove from list"
                                        };
                                        if ui::button(ui, "", words).clicked() {
                                            remove = Some(v.id);
                                        }
                                    }
                                }
                            });
                        });
                    });
                    if (i + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });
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
    pub(super) fn ready_window(&mut self, ctx: &egui::Context) {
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

        if self.palette.is_some() || self.tour_step.is_some() {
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
            if ctx.egui_wants_keyboard_input() {
                self.ready_notice(ctx, &list);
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
        // Counts, not borrows (the pop-up below changes the rows).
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
                ctx.request_repaint_after(Duration::from_millis(250));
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
            ctx.request_repaint_after(Duration::from_millis(500).saturating_sub(t.elapsed()));
        }
        let rows = self.batch.rows.len();
        let (mut go, mut later, mut close) = (false, false, false);
        let mut review: Option<u64> = None;
        let modal = egui::Modal::new(egui::Id::unique("ready_to_push"))
            .backdrop_color(ui::BACKDROP())
            .show(ctx, |ui| {
                ui.set_width(520.0_f32.min(ctx.content_rect().width() - 80.0));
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
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(ui::icon::CIRCLE_CHECK)
                            .size(ui::TITLE)
                            .color(ACCENT()),
                    );
                    ui.label(ui::semibold(title, ui::HEADING));
                });
                if !started {
                    let others = self.work_running();
                    ui.label(ui::muted(if others.is_empty() {
                        "The checks passed. Push from here, or open the full review first."
                            .to_string()
                    } else {
                        format!(
                            "The checks passed. {} keeps going meanwhile.",
                            others.join(", ")
                        )
                    }));
                }
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .max_height(ctx.content_rect().height() * 0.55)
                    .show(ui, |ui| {
                        review = self.batch_rows_ui(ui);
                    });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if running && in_turn > 1 {
                        ui::spinner(ui);
                        ui.label(format!(
                            "Pushing {} of {in_turn}…",
                            (finished_n + 1).min(in_turn)
                        ));
                    } else if let Some(secs) = closes_in {
                        ui.label(ui::muted(format!("This window will close in {secs}…")));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !started {
                            let label = if rows == 1 {
                                "Push to GitHub".to_string()
                            } else {
                                format!("Push {n} project{}", if n == 1 { "" } else { "s" })
                            };
                            go = ui::primary_glow(ui, &label, n > 0 && armed).clicked();
                            later = ui::button(ui, "", "Later").clicked();
                        } else if !running {
                            close = ui::button(ui, "", "Close").clicked();
                        }
                    });
                });
                if !started {
                    ui.add_space(4.0);
                    ui::switch(
                        ui,
                        &mut self.ready_dont_show,
                        "Don't show this; the list is enough",
                    );
                }
            });
        // Ctrl+Enter pushes, as on the review page.
        if !started && n > 0 && armed {
            go |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Enter));
        }
        if go {
            self.ready.clear();
            self.start_push_all();
            return;
        }
        if modal.should_close() {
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
    fn ready_notice(&mut self, ctx: &egui::Context, list: &[SlotView]) {
        let mut open: Option<u64> = None;
        let mut close = false;
        egui::Area::new(egui::Id::unique("ready_notice"))
            .anchor(egui::Align2::RIGHT_BOTTOM, [-20.0, -96.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(ui::CARD())
                    .stroke(egui::Stroke::new(1.0_f32, ACCENT()))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_max_width(320.0);
                        let names: Vec<&str> = list.iter().map(|v| v.slug.as_str()).collect();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(ui::icon::CIRCLE_CHECK).color(ACCENT()));
                            ui.add(
                                egui::Label::new(ui::semibold(
                                    format!("{} ready to push", names.join(", ")),
                                    ui::BODY,
                                ))
                                .wrap(),
                            );
                        });
                        ui.horizontal(|ui| {
                            if ui::small_btn(ui, "Review").clicked() {
                                open = list.first().map(|v| v.id);
                            }
                            if ui::small_btn(ui, "Later").clicked() {
                                close = true;
                            }
                        });
                    });
            });
        if close {
            self.ready.clear();
        }
        if let Some(id) = open {
            self.ready.clear();
            self.select_slot(id);
            self.open_review();
        }
    }

    /// "A newer zip of cachyplay is already in the list".
    pub(super) fn replace_window(&mut self, ctx: &egui::Context) {
        let Some((id, s)) = self.replace_ask.as_ref() else {
            return;
        };
        let (id, slug) = (*id, s.slug.clone());
        let busy = self
            .slot_views()
            .into_iter()
            .find(|v| v.id == id)
            .is_some_and(|v| matches!(v.state, SlotState::Working { .. } | SlotState::Waiting));
        let mut choice: Option<bool> = None;
        let modal = egui::Modal::new(egui::Id::unique("replace_zip"))
            .backdrop_color(ui::BACKDROP())
            .show(ctx, |ui| {
            ui.set_width(440.0_f32.min(ctx.content_rect().width() - 80.0));
            ui.label(ui::semibold(format!("{slug} is already in the list"), ui::HEADING));
            ui.add(
                egui::Label::new(if busy {
                    "Replace it with the zip you just chose? Its checks stop, and the new zip takes its place."
                } else {
                    "Replace it with the zip you just chose, or keep both?"
                })
                .wrap(),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui::primary(ui, "Replace", true).clicked() {
                    choice = Some(true);
                }
                if ui::button(ui, "", "Keep both").clicked() {
                    choice = Some(false);
                }
            });
        });
        if modal.should_close() && choice.is_none() {
            choice = Some(false);
        }
        if let Some(replace) = choice {
            let (id, s) = self.replace_ask.take().unwrap();
            if replace {
                self.replace_slot(id, *s);
            } else {
                self.add_slot(*s);
            }
            self.tab = Tab::Stage;
            self.recompute_mode();
        }
    }

    /// Closing while projects are being checked or pushed: ask first. GitHub
    /// builds don't count: they keep going and are followed again next time.
    pub(super) fn quit_window(&mut self, ctx: &egui::Context) {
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
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quit_ok
            && !self.work_running().is_empty()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.quit_ask = true;
        }
        if !self.quit_ask {
            return;
        }
        let work = self.work_running();
        if work.is_empty() {
            self.quit_ask = false;
            return;
        }
        let mut quit = false;
        let mut stay = false;
        let modal = egui::Modal::new(egui::Id::unique("quit_ask"))
            .backdrop_color(ui::BACKDROP())
            .show(ctx, |ui| {
            ui.set_width(440.0_f32.min(ctx.content_rect().width() - 80.0));
            ui.label(ui::semibold("Close StowLock with work still running?", ui::HEADING));
            ui.add(
                egui::Label::new(format!(
                    "{} {} still going. Closing stops {}. GitHub builds keep going, and StowLock follows them again when you open it.",
                    work.join(", "),
                    if work.len() == 1 { "is" } else { "are" },
                    if work.len() == 1 { "it" } else { "them" }
                ))
                .wrap(),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui::primary(ui, "Keep working", true).clicked() {
                    stay = true;
                }
                if ui
                    .add(
                        egui::Button::new(ui::semibold("Close anyway", ui::BODY).color(ui::CARD()))
                            .fill(ERROR()),
                    )
                    .clicked()
                {
                    quit = true;
                }
            });
        });
        if modal.should_close() {
            stay = true;
        }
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
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// The window title and the taskbar icon say what's going on, so you can
    /// see it from another app ("StowLock: 1 checking, 1 building").
    pub(super) fn show_progress_outside(&mut self, ctx: &egui::Context) {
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
        let mut parts = Vec::new();
        if checking > 0 {
            parts.push(format!("{checking} checking"));
        }
        if !building.is_empty() {
            parts.push(format!("{} building", building.len()));
        }
        if ready > 0 {
            parts.push(format!("{ready} ready"));
        }
        let title = if parts.is_empty() {
            "StowLock".to_string()
        } else {
            format!("StowLock: {}", parts.join(", "))
        };
        // Progress: the furthest-behind build (or none).
        let progress = building
            .iter()
            .cloned()
            .fold(None, |m: Option<f32>, f| Some(m.map_or(f, |m| m.min(f))));
        let count = checking + building.len() + ready;
        let key = format!("{title}|{count}|{:.2}", progress.unwrap_or(-1.0));
        if key == self.taskbar {
            return;
        }
        self.taskbar = key;
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        std::thread::spawn(move || proc::taskbar_progress(count, progress));
    }
}
