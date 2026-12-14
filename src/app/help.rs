// SPDX-License-Identifier: GPL-3.0-or-later
//! Help: keyboard shortcuts, the command palette (Ctrl+K) and
//! the tour.
use super::*;

/// Something the palette, the Help menu or a shortcut can do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Cmd {
    Go(Tab),
    OpenZip,
    CheckUpdates,
    SelfTest,
    Shortcuts,
    Tour,
    /// Show a project from the list.
    Switch(u64),
    /// Everything going on.
    Overview,
    /// Push every project that's ready, from one page.
    PushAll,
    /// Run the checks again on the project on screen.
    Recheck,
}

/// Every command: (what it's called, its shortcut, what it does).
pub(super) const COMMANDS: [(&str, &str, Cmd); 17] = [
    ("Open a project zip", "Ctrl+O", Cmd::OpenZip),
    ("Go to Stage", "Ctrl+1", Cmd::Go(Tab::Stage)),
    ("Go to Projects", "Ctrl+2", Cmd::Go(Tab::Projects)),
    ("Go to History", "Ctrl+3", Cmd::Go(Tab::History)),
    ("Go to Health", "Ctrl+4", Cmd::Go(Tab::Health)),
    ("Write a bug report", "Ctrl+5", Cmd::Go(Tab::Report)),
    ("Open Settings", "Ctrl+,", Cmd::Go(Tab::Settings)),
    ("Check for updates", "", Cmd::CheckUpdates),
    ("Run the self-test", "", Cmd::SelfTest),
    ("Keyboard shortcuts", "F1", Cmd::Shortcuts),
    ("Take the tour", "", Cmd::Tour),
    ("Push (on the review screen)", "Ctrl+Enter", Cmd::Shortcuts),
    ("Everything going on", "", Cmd::Overview),
    ("Push all ready projects", "", Cmd::PushAll),
    ("Re-check this project", "", Cmd::Recheck),
    ("Next project in the list", "Alt+Down", Cmd::Shortcuts),
    ("Previous project in the list", "Alt+Up", Cmd::Shortcuts),
];

/// The tour: one card per part of the window.
pub(super) const TOUR: [(&str, &str); 6] = [
    (
        "Welcome to StowLock",
        "StowLock turns a project zip into a tested GitHub release. This short tour shows where things are. You can take it again any time from Settings › Help.",
    ),
    (
        "Stage",
        "Drop a zip here (or press Ctrl+O). StowLock unpacks it into its project folder, runs the same checks GitHub will, and scans for secrets before anything is pushed.",
    ),
    (
        "Projects",
        "Everything in your workspace and on GitHub, plus any stagings you didn't push. Nothing is lost until you delete it.",
    ),
    (
        "History and Health",
        "History lists every push and archive. Health shows what's working, the tools you have, and anything that needs fixing.",
    ),
    (
        "Settings and help",
        "Settings (bottom of the sidebar) has Help: the shortcuts, this tour, and bug reports, which hide your name, folders and other private things before you save or copy them.",
    ),
    (
        "Shortcuts",
        "Press Ctrl+K to find any command by typing, or F1 to see every shortcut.",
    ),
];

/// The command palette's state while it's open.
#[derive(Default)]
pub(super) struct Palette {
    pub(super) query: String,
    pub(super) selected: usize,
}

/// Commands whose name contains every word typed (any order, any case),
/// plus "Switch to …" for each project in the list.
pub(super) fn matching_with(
    query: &str,
    extra: Vec<(String, String, Cmd)>,
) -> Vec<(String, String, Cmd)> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    extra
        .into_iter()
        .chain(
            COMMANDS
                .iter()
                .map(|(n, k, c)| (n.to_string(), k.to_string(), *c)),
        )
        .filter(|(name, keys, _)| {
            let hay = format!("{} {}", name.to_lowercase(), keys.to_lowercase());
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}

impl App {
    pub(super) fn run_cmd(&mut self, cmd: Cmd) {
        self.palette = None;
        match cmd {
            Cmd::Go(Tab::Report) => {
                self.open_bug_report();
                self.tab = Tab::Report;
            }
            Cmd::Go(Tab::Projects) => {
                self.refresh_attempts();
                self.tab = Tab::Projects;
            }
            Cmd::Go(t) => self.tab = t,
            Cmd::OpenZip => self.pick_zip(),
            Cmd::CheckUpdates => self.check_updates(true),
            Cmd::SelfTest => {
                self.tab = Tab::Health;
                self.run_selftest();
            }
            Cmd::Shortcuts => self.show_shortcuts = true,
            Cmd::Tour => self.tour_step = Some(0),
            Cmd::Switch(id) => self.select_slot(id),
            Cmd::Overview => {
                self.tab = Tab::Overview;
                self.scroll_top = true;
            }
            Cmd::PushAll => self.open_push_all(),
            Cmd::Recheck => {
                if self.busy.is_some() {
                    self.toast("Please wait for the current step to finish.");
                } else if self.session.stage.is_none() {
                    self.toast("Load a project zip first: there's nothing to check yet.");
                } else {
                    self.tab = Tab::Stage;
                    self.recheck();
                }
            }
        }
    }

    /// Keyboard shortcuts that work everywhere.
    pub(super) fn shortcuts(&mut self) {
        use crate::gui::keys;
        let alt_down = self.keys.iter().position(|k| k.alt && k.text == keys::DOWN);
        let alt_up = self.keys.iter().position(|k| k.alt && k.text == keys::UP);
        if let Some(i) = alt_down.or(alt_up) {
            self.keys.remove(i);
            self.key_used = true;
            self.cycle_slot(alt_down.is_some());
        }
        if self.key("k", true) {
            self.palette = match self.palette {
                Some(_) => None,
                None => Some(Palette::default()),
            };
        }
        if self.key(keys::F1, false) {
            self.show_shortcuts = !self.show_shortcuts;
        }
        if self.key(",", true) {
            self.run_cmd(Cmd::Go(Tab::Settings));
        }
        let tabs = [
            Tab::Stage,
            Tab::Projects,
            Tab::History,
            Tab::Health,
            Tab::Report,
        ];
        for (n, digit) in ["1", "2", "3", "4", "5"].iter().enumerate() {
            if self.key(digit, true) {
                self.run_cmd(Cmd::Go(tabs[n]));
            }
        }
        if self.keys.iter().any(|k| k.is(keys::ESCAPE, false)) {
            let closed = if self.palette.is_some() {
                self.palette = None;
                true
            } else if self.show_shortcuts {
                self.show_shortcuts = false;
                true
            } else if self.show_uninstall {
                // Nothing has been removed until its button is pressed.
                self.show_uninstall = false;
                true
            } else if self.tour_step.is_some() {
                self.end_tour();
                true
            } else {
                false
            };
            // One Esc closes one thing: the page underneath (the review
            // page, Push all) doesn't also go back.
            if closed {
                self.key(keys::ESCAPE, false);
            }
        }
    }

    pub(super) fn end_tour(&mut self) {
        self.tour_step = None;
        // Not signed in yet: the tour ends on the GitHub account panel.
        if !self.env.ready() {
            self.tab = Tab::Settings;
        }
        if !self.config.tour_seen {
            self.config.tour_seen = true;
            self.save_config();
        }
    }

    /// The palette, the shortcuts list and the tour.
    pub(super) fn help_windows(&mut self, m: &mut Pop) {
        if self.palette.is_some() {
            self.palette_window(m);
        }
        if self.show_shortcuts && m.claim("Keyboard shortcuts", 440.0, "shortcuts") {
            if m.closed("shortcuts") {
                self.show_shortcuts = false;
            }
            let d = &mut m.d;
            let row = |d: &mut Doc, keys: &str, what: &str| {
                d.row(|r| {
                    r.text(what);
                    r.fill();
                    r.text(t(keys).mono().tone(doc::ACCENT));
                });
            };
            row(d, "Ctrl+K", "Find any command");
            for (name, keys, _) in COMMANDS.iter().filter(|c| !c.1.is_empty()) {
                row(d, keys, name);
            }
            row(d, "Esc", "Close this, the palette or the tour");
        }
        if let Some(step) = self.tour_step {
            self.tour_card(step);
        }
    }

    /// One card of the tour, in the corner so it doesn't cover what it's
    /// describing.
    fn tour_card(&mut self, step: usize) {
        let (title, body) = TOUR[step.min(TOUR.len() - 1)];
        let mut ev = std::mem::take(&mut self.notice_events);
        let mut d = Doc::new("notice", &mut ev, 340.0);
        let last = step + 1 >= TOUR.len();
        let (mut go, mut back, mut skip) = (false, false, false);
        d.card_active(true, |d| {
            d.text(muted(format!("{} of {}", step + 1, TOUR.len())).small());
            d.text(t(title).heading());
            d.text(body);
            d.space(6.0);
            d.row(|r| {
                if !last {
                    skip = r.button("Skip the tour");
                }
                r.fill();
                if step > 0 {
                    back = r.button("Back");
                }
                go = r.primary(if last { "Done" } else { "Next" }, true);
            });
        });
        self.notice = d.into_rows();
        self.notice_events = ev;
        let next = if go {
            Some(if last { None } else { Some(step + 1) })
        } else if back {
            Some(Some(step.saturating_sub(1)))
        } else if skip {
            Some(None)
        } else {
            None
        };
        match next {
            Some(Some(s)) => {
                self.tour_step = Some(s);
                // Show the part of the window each card talks about.
                self.tab = match s {
                    2 => Tab::Projects,
                    3 => Tab::Health,
                    4 => Tab::Settings,
                    _ => Tab::Stage,
                };
            }
            Some(None) => self.end_tour(),
            None => {}
        }
    }

    fn palette_window(&mut self, m: &mut Pop) {
        if !m.claim("Find a command", 480.0, "palette") {
            return;
        }
        let Some(mut p) = self.palette.take() else {
            return;
        };
        let closed = m.closed("palette");
        let extra: Vec<(String, String, Cmd)> = self
            .slot_views()
            .into_iter()
            .filter(|v| !v.current || self.tab != Tab::Stage)
            .map(|v| {
                (
                    format!("Switch to {}", v.slug),
                    v.state.words(),
                    Cmd::Switch(v.id),
                )
            })
            .collect();
        let found = matching_with(&p.query, extra);
        p.selected = p.selected.min(found.len().saturating_sub(1));
        if self.key(crate::gui::keys::DOWN, false) && p.selected + 1 < found.len() {
            p.selected += 1;
        }
        if self.key(crate::gui::keys::UP, false) {
            p.selected = p.selected.saturating_sub(1);
        }
        let mut run: Option<Cmd> = None;
        let d = &mut m.d;
        let mut enter = false;
        d.row(|r| {
            enter = r
                .input_focused("Find a command", &mut p.query, "Type a command…")
                .enter;
        });
        if enter || self.key(crate::gui::keys::ENTER, false) {
            run = found.get(p.selected).map(|f| f.2);
        }
        d.space(4.0);
        if found.is_empty() {
            d.text(muted("Nothing matches."));
        }
        for (i, (name, keys, cmd)) in found.iter().enumerate() {
            let on = i == p.selected;
            // A whole row to click, highlighted across when chosen (as in
            // Settings' list), with its shortcut at the end.
            let icon = if on { ui::icon::CHEVRON } else { "" };
            if d.nav(icon, name, on, |r| {
                // Its own column, so the shortcuts line up.
                r.text(t(keys).mono().small().muted().width(64));
            }) {
                run = Some(*cmd);
            }
        }
        if let Some(c) = run {
            self.run_cmd(c);
        } else if !closed {
            self.palette = Some(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_finds_commands_by_any_words() {
        let names = |q: &str| {
            matching_with(q, Vec::new())
                .into_iter()
                .map(|c| c.0)
                .collect::<Vec<String>>()
        };
        assert_eq!(names("zip"), ["Open a project zip"]);
        assert_eq!(names("SETTINGS"), ["Open Settings"]);
        assert!(names("tour take").iter().any(|n| n == "Take the tour"));
        assert!(names("ctrl+3").iter().any(|n| n == "Go to History"));
        assert!(names("nothing like this").is_empty());
        assert_eq!(names("").len(), COMMANDS.len());
    }

    #[test]
    fn every_tour_card_and_shortcut_is_distinct() {
        let mut keys: Vec<&str> = COMMANDS
            .iter()
            .map(|c| c.1)
            .filter(|k| !k.is_empty())
            .collect();
        let n = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), n, "two commands share a shortcut");
        assert!(TOUR.iter().all(|(t, b)| !t.is_empty() && b.len() > 20));
    }
}
