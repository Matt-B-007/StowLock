// SPDX-License-Identifier: GPL-3.0-or-later
//! How StowLock's screens say what they show: each screen fills a [`Doc`],
//! a list of rows (a heading, a line of text and buttons, a setting, a job's
//! lane), and the window (ui/doc.slint) draws them. Rows in a card each draw
//! their slice of it, so a card is simply the rows built inside `card`.
//!
//! It works like drawing every frame: a button is asked `if r.button("Copy")`
//! and answers true on the frame after it was clicked; a field is given the
//! `String` it edits and finds the user's typing in it. So a screen is plain
//! code from top to bottom, with no state of its own to keep in step.

use std::collections::HashMap;

/// A colour for text, badges and lights.
pub type Tone = &'static str;
pub const NORMAL: Tone = "";
pub const MUTED: Tone = "muted";
pub const SUCCESS: Tone = "success";
pub const WARNING: Tone = "warning";
pub const ERROR: Tone = "error";
pub const ACCENT: Tone = "accent";
pub const INFO: Tone = "info";

/// What happened in the window since the last frame: the one click, and
/// what was typed into which field.
#[derive(Default, Debug)]
pub struct Events {
    pub clicked: Option<String>,
    pub edits: HashMap<String, String>,
}

impl Events {
    pub fn click(&mut self, id: &str) {
        self.clicked = Some(id.to_string());
    }
    /// Whether anything is still waiting to be handled.
    pub fn pending(&self) -> bool {
        self.clicked.is_some() || !self.edits.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ItemSpec {
    pub kind: &'static str,
    pub text: String,
    pub sub: String,
    pub icon: String,
    pub id: String,
    pub value: String,
    pub tip: String,
    pub tone: Tone,
    pub style: &'static str,
    pub on: bool,
    pub enabled: bool,
    pub fraction: f32,
    pub size: i32,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RowSpec {
    pub kind: &'static str,
    pub card: &'static str,
    pub tone: &'static str,
    pub inset: &'static str,
    pub gap: i32,
    pub indent: i32,
    pub text: String,
    pub sub: String,
    pub value: String,
    pub id: String,
    pub on: bool,
    pub fraction: f32,
    pub items: Vec<ItemSpec>,
}

impl RowSpec {
    fn new(kind: &'static str) -> Self {
        RowSpec {
            kind,
            ..Default::default()
        }
    }
}

/// Text with its look.
/// About how wide `text` is drawn, at `per_char` px a letter (generous, so a
/// row laid out by it fits).
pub fn est_width(text: &str, per_char: f32) -> f32 {
    text.chars().count() as f32 * per_char
}

/// About how wide an item is drawn (generous), for laying out a row that
/// wraps.
fn est_item(it: &ItemSpec) -> f32 {
    let icon = if it.icon.is_empty() { 0.0 } else { 24.0 };
    match it.kind {
        "button" | "primary" | "danger" | "secondary" | "ghost" => {
            est_width(&it.text, 8.2) + icon + 34.0
        }
        "small" => est_width(&it.text, 7.6) + icon + 26.0,
        "link" => est_width(&it.text, 8.0) + icon + 20.0,
        "text" if it.size > 0 => it.size as f32,
        "text" => est_width(&it.text, if it.style == "small" { 6.8 } else { 7.6 }),
        "tick" | "switch" | "radio" => est_width(&it.text, 7.6) + 34.0,
        "icon" | "orb" | "spinner" => 22.0,
        _ => 120.0,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Txt {
    pub text: String,
    pub tone: Tone,
    pub style: &'static str,
    pub elide: bool,
    pub center: bool,
    pub width: i32,
    pub tip: String,
    /// Room kept for this many lines, so words that change while something
    /// runs don't move what's below.
    pub lines: u8,
}

impl Txt {
    pub fn new(text: impl Into<String>) -> Self {
        Txt {
            text: text.into(),
            ..Default::default()
        }
    }
    pub fn muted(mut self) -> Self {
        self.tone = MUTED;
        self
    }
    pub fn tone(mut self, t: Tone) -> Self {
        self.tone = t;
        self
    }
    pub fn small(mut self) -> Self {
        self.style = if self.style == "mono" {
            "small-mono"
        } else {
            "small"
        };
        self
    }
    pub fn mono(mut self) -> Self {
        self.style = if self.style == "small" {
            "small-mono"
        } else {
            "mono"
        };
        self
    }
    pub fn strong(mut self) -> Self {
        self.style = "strong";
        self
    }
    pub fn heading(mut self) -> Self {
        self.style = "heading";
        self
    }
    pub fn display(mut self) -> Self {
        self.style = "display";
        self
    }
    /// A fixed width (logical pixels): a column of labels lines up.
    pub fn width(mut self, px: i32) -> Self {
        self.width = px;
        self
    }
    /// Centred on its line.
    pub fn center(mut self) -> Self {
        self.center = true;
        self
    }
    /// One line, cut short with "…" rather than wrapped.
    pub fn elide(mut self) -> Self {
        self.elide = true;
        self
    }
    pub fn tip(mut self, tip: impl Into<String>) -> Self {
        self.tip = tip.into();
        self
    }
    /// Always as tall as `n` lines (it can still wrap to more).
    pub fn lines(mut self, n: u8) -> Self {
        self.lines = n;
        self
    }
}

impl From<&str> for Txt {
    fn from(s: &str) -> Self {
        Txt::new(s)
    }
}
impl From<String> for Txt {
    fn from(s: String) -> Self {
        Txt::new(s)
    }
}
impl From<&String> for Txt {
    fn from(s: &String) -> Self {
        Txt::new(s.clone())
    }
}

pub fn t(text: impl Into<String>) -> Txt {
    Txt::new(text)
}
pub fn muted(text: impl Into<String>) -> Txt {
    Txt::new(text).muted()
}

/// A tile in a row of tiles (Health's areas).
#[derive(Debug, Clone, Default)]
pub struct Tile {
    pub title: String,
    pub note: String,
    pub tone: Tone,
    pub tip: String,
}

/// One region of the window being described this frame.
pub struct Doc<'a> {
    region: &'static str,
    ev: &'a mut Events,
    rows: Vec<RowSpec>,
    ids: HashMap<String, usize>,
    gap: i32,
    /// Cards being built: where each started (nested ones become insets).
    cards: Vec<(usize, &'static str)>,
    width: f32,
}

impl<'a> Doc<'a> {
    pub fn new(region: &'static str, ev: &'a mut Events, width: f32) -> Self {
        Doc {
            region,
            ev,
            rows: Vec::new(),
            ids: HashMap::new(),
            gap: 0,
            cards: Vec::new(),
            width,
        }
    }

    /// The region's width last frame (for layouts that change when narrow).
    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn into_rows(mut self) -> Vec<RowSpec> {
        // Space asked for after the last row stands on its own.
        if self.gap > 0 {
            let mut row = RowSpec::new("space");
            row.value = self.gap.to_string();
            self.rows.push(row);
        }
        self.rows
    }

    /// A stable name for a control: its region, kind and words, numbered when
    /// the same words appear twice.
    fn id(&mut self, kind: &str, words: &str) -> String {
        let base = format!("{}:{kind}:{words}", self.region);
        let n = self.ids.entry(base.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            base
        } else {
            format!("{base}#{n}")
        }
    }

    fn take_click(&mut self, id: &str) -> bool {
        if self.ev.clicked.as_deref() == Some(id) {
            self.ev.clicked = None;
            true
        } else {
            false
        }
    }

    /// A click on a raw id (a pop-up's close, say).
    pub fn take_raw(&mut self, id: &str) -> bool {
        self.take_click(id)
    }

    /// A click on `id` carrying a choice ("id=3").
    fn take_choice(&mut self, id: &str) -> Option<usize> {
        let c = self.ev.clicked.as_deref()?;
        let rest = c.strip_prefix(id)?.strip_prefix('=')?;
        let n = rest.parse::<f32>().ok()? as usize;
        self.ev.clicked = None;
        Some(n)
    }

    fn push(&mut self, mut row: RowSpec) {
        // An icon inside words is drawn in the words' own font, which has no
        // such letter: it came out as a "6". Icons have their own item.
        debug_assert!(
            !row.items
                .iter()
                .filter(|i| i.kind != "icon")
                .map(|i| i.text.as_str())
                .chain([row.text.as_str(), row.sub.as_str()])
                .any(|t| t.contains(|c| ('\u{e000}'..='\u{f8ff}').contains(&c))),
            "an icon in the words: {row:?}"
        );
        row.gap += std::mem::take(&mut self.gap);
        self.rows.push(row);
    }

    // ------------------------------------------------------------ rows

    /// Space before the next row.
    pub fn space(&mut self, px: f32) {
        self.gap += px.round() as i32;
    }

    /// A place a section's name scrolls to (Settings' list).
    pub fn anchor(&mut self, name: &str) {
        let mut row = RowSpec::new("space");
        row.id = format!("anchor:{name}");
        row.value = "0".into();
        self.push(row);
    }

    pub fn divider(&mut self) {
        self.push(RowSpec::new("divider"));
    }

    /// A screen's title and the line under it.
    pub fn title(&mut self, title: &str, sub: &str) {
        self.title_with(title, sub, |_| {});
    }

    /// A title with buttons on the right.
    pub fn title_with(&mut self, title: &str, sub: &str, add: impl FnOnce(&mut Row<'_, 'a>)) {
        let mut row = RowSpec::new("title");
        row.text = title.into();
        row.sub = sub.into();
        let items = self.items(add);
        row.items = items;
        self.push(row);
    }

    /// A small capitals heading for a section.
    pub fn heading(&mut self, text: &str) {
        self.heading_with(text, |_| {});
    }

    pub fn heading_with(&mut self, text: &str, add: impl FnOnce(&mut Row<'_, 'a>)) {
        let mut row = RowSpec::new("heading");
        // Its name as written (screen readers, tests); shown in capitals.
        row.text = text.into();
        row.value = heading_case(text);
        row.items = self.items(add);
        // At the right edge: words here keep their own width.
        for it in &mut row.items {
            if it.kind == "text" && it.size == 0 {
                it.size = -1;
            }
        }
        self.push(row);
    }

    /// A paragraph.
    pub fn text(&mut self, t: impl Into<Txt>) {
        self.row(|r| r.text(t));
    }

    /// Things side by side.
    pub fn row(&mut self, add: impl FnOnce(&mut Row<'_, 'a>)) {
        let items = self.items(add);
        // Only controls (nothing that can shrink: wrapping words, a field)
        // and too many for the width: they go on to another line.
        let shrinks = items.iter().any(|i| {
            (i.kind == "text" && i.size == 0) || i.kind == "input" || i.kind == "progress"
        });
        if !shrinks && items.len() > 1 && self.row_need(&items) > self.row_room() {
            self.push_wrapped(items);
            return;
        }
        let mut row = RowSpec::new("items");
        row.items = Self::packed(items);
        self.push(row);
    }

    /// The room inside the cards a row is in (20 px each side).
    fn row_room(&self) -> f32 {
        self.width - 40.0 * self.cards.len() as f32 - 8.0
    }

    fn row_need(&self, items: &[ItemSpec]) -> f32 {
        items
            .iter()
            .filter(|i| i.kind != "fill")
            .map(|i| est_item(i) + 8.0)
            .sum()
    }

    /// A line of buttons (and words) that goes on to another line when the
    /// page is too narrow for all of it, instead of pushing past the window.
    pub fn row_wrap(&mut self, add: impl FnOnce(&mut Row<'_, 'a>)) {
        let items = self.items(add);
        self.push_wrapped(items);
    }

    fn push_wrapped(&mut self, items: Vec<ItemSpec>) {
        let room = self.row_room();
        let mut lines: Vec<Vec<ItemSpec>> = vec![Vec::new()];
        let mut used = 0.0;
        let mut after: Vec<f32> = items.iter().skip(1).map(est_item).collect();
        after.push(0.0);
        for (it, next) in items.into_iter().zip(after) {
            if it.kind == "fill" {
                continue;
            }
            let w = est_item(&it);
            // An icon goes with the words after it.
            let need = if it.kind == "icon" { w + 8.0 + next } else { w };
            if used + need > room && !lines.last().is_some_and(|l| l.is_empty()) {
                lines.push(Vec::new());
                used = 0.0;
            }
            used += w + 8.0;
            lines.last_mut().expect("a line").push(it);
        }
        for line in lines {
            let mut row = RowSpec::new("items");
            row.items = Self::packed(line);
            self.push(row);
        }
    }

    fn items(&mut self, add: impl FnOnce(&mut Row<'_, 'a>)) -> Vec<ItemSpec> {
        let mut r = Row {
            doc: self,
            items: Vec::new(),
        };
        add(&mut r);
        r.items
    }

    /// A line of things: when nothing in it grows, room at the end keeps
    /// them at their own size, on the left.
    fn packed(mut items: Vec<ItemSpec>) -> Vec<ItemSpec> {
        // Words keep their own width when something else takes the room
        // (a fill), and so do all but the last words in a line: "Goes to"
        // stays beside its address instead of halfway across.
        let has_fill = items.iter().any(|i| i.kind == "fill");
        let last_text = items.iter().rposition(|i| i.kind == "text");
        for (n, it) in items.iter_mut().enumerate() {
            if it.kind == "text" && it.size == 0 && (has_fill || Some(n) != last_text) {
                it.size = -1;
            }
        }
        let grows = items.iter().any(|i| {
            matches!(i.kind, "fill" | "input" | "progress") || (i.kind == "text" && i.size == 0)
        });
        if !grows && !items.is_empty() {
            items.push(ItemSpec {
                kind: "fill",
                ..Default::default()
            });
        }
        items
    }

    /// A setting: its name and a line of help, the control on the right.
    pub fn setting(&mut self, label: &str, help: &str, add: impl FnOnce(&mut Row<'_, 'a>)) {
        let mut row = RowSpec::new("setting");
        row.text = label.into();
        row.sub = help.into();
        row.items = self.items(add);
        for it in &mut row.items {
            if it.kind == "text" && it.size == 0 {
                it.size = -1;
            }
        }
        // The control sits on the right; a field takes the room it's given.
        let grows = row
            .items
            .iter()
            .any(|i| i.kind == "fill" || (i.kind == "input" && i.size <= 0));
        // A field starts at the same place on every line.
        row.on = grows;
        if !grows {
            row.items.insert(
                0,
                ItemSpec {
                    kind: "fill",
                    ..Default::default()
                },
            );
        }
        self.push(row);
    }

    /// A setting that's one switch. True when it was flipped.
    pub fn setting_switch(&mut self, on: &mut bool, label: &str, help: &str) -> bool {
        let mut changed = false;
        self.setting(label, help, |r| changed = r.switch_named(on, label));
        changed
    }

    /// Text to read or copy, in a fixed-width font.
    pub fn code(&mut self, text: &str, label: &str) {
        let mut row = RowSpec::new("code");
        row.text = text.into();
        row.sub = label.into();
        self.push(row);
    }

    /// A live log: one size, following its newest line.
    pub fn code_tail(&mut self, text: &str, label: &str) {
        let mut row = RowSpec::new("code");
        row.text = text.into();
        row.sub = label.into();
        row.on = true;
        self.push(row);
    }

    /// One check job. state: running, passed, failed, waiting, skipped,
    /// github, cancelled.
    pub fn lane(&mut self, name: &str, detail: &str, state: &str, right: &str, fraction: f32) {
        let mut row = RowSpec::new("lane");
        row.text = name.into();
        row.sub = detail.into();
        row.id = state.into();
        row.value = right.into();
        row.fraction = fraction;
        self.push(row);
    }

    /// Steps along the top of Stage: (label, "done" | "current" | "todo" |
    /// "failed" | "stopped" | "skipped").
    pub fn steps(&mut self, steps: &[(&str, &str)]) {
        // Each step: its circle, its name, and the line to the next.
        let need: f32 = steps
            .iter()
            .map(|(l, _)| est_width(l, 8.0) + 26.0 + 44.0)
            .sum();
        let room = self.width - 40.0 * self.cards.len() as f32;
        let short = need > room;
        let mut row = RowSpec::new("steps");
        row.items = steps
            .iter()
            .map(|(label, state)| {
                // Too narrow for every name: only the current step's is shown
                // (the others keep theirs as a tip).
                let current = matches!(*state, "current" | "failed" | "stopped");
                ItemSpec {
                    kind: "step",
                    text: if short && !current {
                        String::new()
                    } else {
                        (*label).into()
                    },
                    tip: (*label).into(),
                    tone: tone_of(state),
                    ..Default::default()
                }
            })
            .collect();
        self.push(row);
    }

    /// A finished section folded to one line. True when it was clicked
    /// (open it, or fold it again).
    pub fn fold(&mut self, title: &str, summary: &str, open: bool) -> bool {
        self.fold_with(title, summary, open, |_| {})
    }

    pub fn fold_with(
        &mut self,
        title: &str,
        summary: &str,
        open: bool,
        add: impl FnOnce(&mut Row<'_, 'a>),
    ) -> bool {
        let id = self.id("fold", title);
        let clicked = self.take_click(&id);
        let mut row = RowSpec::new("fold");
        row.text = title.into();
        row.value = heading_case(title);
        row.sub = summary.into();
        row.on = open;
        row.id = id;
        row.items = self.items(add);
        self.push(row);
        clicked
    }

    /// Tiles, `cols` to a line.
    pub fn tiles(&mut self, cols: usize, tiles: Vec<Tile>) {
        for chunk in tiles.chunks(cols.max(1)) {
            let mut row = RowSpec::new("tiles");
            row.items = chunk
                .iter()
                .map(|t| ItemSpec {
                    kind: "tile",
                    text: t.title.clone(),
                    sub: t.note.clone(),
                    tone: t.tone,
                    tip: t.tip.clone(),
                    ..Default::default()
                })
                .collect();
            // Keep the tiles of a short last line the same width.
            for _ in chunk.len()..cols {
                row.items.push(ItemSpec {
                    kind: "tile-blank",
                    ..Default::default()
                });
            }
            self.push(row);
            self.gap += 10;
        }
        self.gap -= 10;
    }

    /// A sidebar entry. True when clicked.
    pub fn nav(
        &mut self,
        icon: &str,
        label: &str,
        selected: bool,
        add: impl FnOnce(&mut Row<'_, 'a>),
    ) -> bool {
        let id = self.id("nav", label);
        let clicked = self.take_click(&id);
        let mut row = RowSpec::new("nav");
        row.text = label.into();
        row.value = icon.into();
        row.on = selected;
        row.id = id;
        row.items = self.items(add);
        self.push(row);
        clicked
    }

    /// A sidebar entry with a light where the others have an icon; `about` is
    /// what a screen reader says. True when clicked.
    pub fn nav_light(&mut self, light: Tone, label: &str, about: &str) -> bool {
        let id = self.id("nav", label);
        let clicked = self.take_click(&id);
        let mut row = RowSpec::new("nav");
        row.text = label.into();
        row.sub = about.into();
        row.tone = light;
        row.id = id;
        self.push(row);
        clicked
    }

    /// Links in as many rows as the width needs (a row of links doesn't
    /// wrap by itself, and one too long pushes the page past the window).
    /// The one clicked, if any.
    pub fn links(&mut self, labels: &[&'static str]) -> Option<&'static str> {
        let room = self.width();
        let mut rows: Vec<Vec<&'static str>> = vec![Vec::new()];
        let mut used = 0.0;
        for &l in labels {
            let w = est_width(l, 8.6) + 32.0;
            if used + w > room && !rows.last().is_some_and(|r| r.is_empty()) {
                rows.push(Vec::new());
                used = 0.0;
            }
            rows.last_mut().expect("a row").push(l);
            used += w + 8.0;
        }
        let mut pick = None;
        for row in rows {
            self.row(|r| {
                for l in row {
                    if r.link(l) {
                        pick = Some(l);
                    }
                }
            });
        }
        pick
    }

    /// A rendered picture, centred: "hero", "seal", "lock".
    pub fn picture(&mut self, name: &str, width: i32, alt: &str) {
        self.row(|r| {
            r.fill();
            r.picture(name, width, alt);
            r.fill();
        });
    }

    // ------------------------------------------------------------ groups

    /// A card holding the rows built inside it.
    pub fn card<R>(&mut self, add: impl FnOnce(&mut Self) -> R) -> R {
        self.card_tone("normal", add)
    }

    /// A card that glows (active: something's running in it), or warns.
    pub fn card_active<R>(&mut self, active: bool, add: impl FnOnce(&mut Self) -> R) -> R {
        self.card_tone(if active { "active" } else { "normal" }, add)
    }

    /// tone: "normal", "active", "warning", "error".
    pub fn card_tone<R>(&mut self, tone: &'static str, add: impl FnOnce(&mut Self) -> R) -> R {
        self.group(tone, add)
    }

    /// A flat tinted panel for a notice (tone: warning, error, info,
    /// success, accent, muted).
    pub fn banner<R>(&mut self, tone: Tone, add: impl FnOnce(&mut Self) -> R) -> R {
        let t: &'static str = match tone {
            WARNING => "banner-warning",
            ERROR => "banner-error",
            INFO => "banner-info",
            SUCCESS => "banner-success",
            ACCENT => "banner-accent",
            _ => "banner-muted",
        };
        self.group(t, add)
    }

    /// Rows further in from the left: the words under a name that has a
    /// light before it, say.
    pub fn indented(&mut self, px: i32, add: impl FnOnce(&mut Self)) {
        let start = self.rows.len();
        add(self);
        for row in &mut self.rows[start..] {
            row.indent += px;
        }
    }

    /// A panel inside a card (or on its own).
    pub fn inset<R>(&mut self, add: impl FnOnce(&mut Self) -> R) -> R {
        let start = self.rows.len();
        let gap = std::mem::take(&mut self.gap);
        let r = add(self);
        let end = self.rows.len();
        if end > start {
            self.rows[start].gap += gap;
            mark(&mut self.rows[start..end], |row, part| row.inset = part);
        }
        r
    }

    fn group<R>(&mut self, tone: &'static str, add: impl FnOnce(&mut Self) -> R) -> R {
        // Inside a card already: a panel within it instead.
        if !self.cards.is_empty() {
            let start = self.rows.len();
            let r = add(self);
            let end = self.rows.len();
            if end > start {
                mark(&mut self.rows[start..end], |row, part| row.inset = part);
            }
            return r;
        }
        let start = self.rows.len();
        let gap = std::mem::take(&mut self.gap);
        self.cards.push((start, tone));
        let r = add(self);
        self.cards.pop();
        let end = self.rows.len();
        if end == start {
            return r;
        }
        self.rows[start].gap += gap;
        mark(&mut self.rows[start..end], |row, part| {
            row.card = part;
            row.tone = tone;
        });
        // The space between cards.
        self.gap += 10;
        r
    }
}

/// Mark rows as the top, middle and bottom of a group (or the only row).
fn mark(rows: &mut [RowSpec], mut set: impl FnMut(&mut RowSpec, &'static str)) {
    let n = rows.len();
    for (i, row) in rows.iter_mut().enumerate() {
        let part = match (i == 0, i + 1 == n) {
            (true, true) => "single",
            (true, false) => "top",
            (false, true) => "bottom",
            _ => "mid",
        };
        set(row, part);
    }
}

fn tone_of(step: &str) -> Tone {
    match step {
        "done" => "done",
        "current" => "current",
        "failed" => "failed",
        "stopped" => "stopped",
        "skipped" => "skipped",
        _ => "todo",
    }
}

/// "Checks, like GitHub" → "CHECKS, LIKE GITHUB".
pub fn heading_case(text: &str) -> String {
    text.to_uppercase()
}

/// What a text field reports.
#[derive(Debug, Default, Clone, Copy)]
pub struct Typed {
    /// The text changed this frame.
    pub changed: bool,
    /// Enter was pressed in it.
    pub enter: bool,
}

/// A line of things side by side, inside a row.
pub struct Row<'d, 'a> {
    doc: &'d mut Doc<'a>,
    items: Vec<ItemSpec>,
}

/// A button to add: built up, then asked with [`Row::add`].
#[derive(Debug, Clone)]
pub struct B {
    kind: &'static str,
    label: String,
    icon: String,
    enabled: bool,
    tip: String,
    glow: bool,
    flush: bool,
    name: Option<String>,
}

impl B {
    fn new(kind: &'static str, label: &str) -> Self {
        B {
            kind,
            label: label.into(),
            icon: String::new(),
            flush: false,
            enabled: true,
            tip: String::new(),
            glow: false,
            name: None,
        }
    }
    pub fn button(label: &str) -> Self {
        B::new("button", label)
    }
    pub fn primary(label: &str) -> Self {
        B::new("primary", label)
    }
    pub fn danger(label: &str) -> Self {
        B::new("danger", label)
    }
    pub fn small(label: &str) -> Self {
        B::new("small", label)
    }
    pub fn link(label: &str) -> Self {
        B::new("ghost", label)
    }
    /// A link at the start of a line: its words begin where the lines above
    /// and below begin.
    pub fn flush(mut self) -> Self {
        self.flush = true;
        self
    }
    pub fn icon(mut self, icon: &str) -> Self {
        self.icon = icon.into();
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub fn tip(mut self, tip: impl Into<String>) -> Self {
        self.tip = tip.into();
        self
    }
    pub fn glow(mut self, on: bool) -> Self {
        self.glow = on;
        self
    }
    /// The name a screen reader (and a test) knows it by, when the words
    /// alone aren't enough.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
}

impl<'d, 'a> Row<'d, 'a> {
    fn push(&mut self, it: ItemSpec) {
        self.items.push(it);
    }

    /// Text; wraps unless made to elide.
    pub fn text(&mut self, t: impl Into<Txt>) {
        let t = t.into();
        self.push(ItemSpec {
            kind: "text",
            text: t.text,
            tone: t.tone,
            style: t.style,
            on: t.elide,
            tip: t.tip,
            icon: if t.center {
                "center".into()
            } else {
                String::new()
            },
            size: t.width,
            fraction: f32::from(t.lines),
            enabled: true,
            ..Default::default()
        });
    }

    pub fn muted(&mut self, text: impl Into<String>) {
        self.text(Txt::new(text).muted());
    }

    /// A Lucide icon (crate::ui::icon).
    pub fn icon(&mut self, glyph: &str, tone: Tone) {
        self.push(ItemSpec {
            kind: "icon",
            text: glyph.into(),
            tone,
            ..Default::default()
        });
    }

    pub fn badge(&mut self, text: &str, tone: Tone) {
        self.push(ItemSpec {
            kind: "badge",
            text: text.into(),
            tone,
            ..Default::default()
        });
    }

    /// A badge filled with its colour.
    pub fn pill(&mut self, text: &str, tone: Tone, filled: bool) {
        self.push(ItemSpec {
            kind: "badge",
            text: text.into(),
            tone,
            on: filled,
            ..Default::default()
        });
    }

    /// A status light.
    pub fn orb(&mut self, tone: Tone) {
        self.push(ItemSpec {
            kind: "orb",
            tone,
            ..Default::default()
        });
    }

    pub fn spinner(&mut self) {
        self.push(ItemSpec {
            kind: "spinner",
            ..Default::default()
        });
    }

    pub fn ring(&mut self, fraction: f32, big: &str, small: &str, tone: Tone) {
        self.push(ItemSpec {
            kind: "ring",
            fraction,
            text: big.into(),
            sub: small.into(),
            tone,
            ..Default::default()
        });
    }

    pub fn picture(&mut self, name: &str, width: i32, alt: &str) {
        self.push(ItemSpec {
            kind: "picture",
            text: name.into(),
            sub: alt.into(),
            size: width,
            ..Default::default()
        });
    }

    pub fn progress(&mut self, fraction: f32, width: i32) {
        self.push(ItemSpec {
            kind: "progress",
            fraction,
            size: width,
            ..Default::default()
        });
    }

    /// Room that grows, pushing what follows to the right.
    pub fn fill(&mut self) {
        self.push(ItemSpec {
            kind: "fill",
            ..Default::default()
        });
    }

    /// Any button. True on the frame after it was clicked.
    pub fn add(&mut self, b: B) -> bool {
        let words = b.name.clone().unwrap_or_else(|| {
            if b.label.is_empty() {
                b.tip.clone()
            } else {
                b.label.clone()
            }
        });
        let id = self.doc.id(b.kind, &words);
        let clicked = b.enabled && self.doc.take_click(&id);
        self.push(ItemSpec {
            kind: b.kind,
            text: b.label,
            icon: b.icon,
            id,
            tip: b.tip,
            on: b.glow,
            enabled: b.enabled,
            sub: b.name.unwrap_or_default(),
            style: if b.flush { "flush" } else { "" },
            ..Default::default()
        });
        clicked
    }

    pub fn button(&mut self, label: &str) -> bool {
        self.add(B::button(label))
    }

    pub fn button_icon(&mut self, icon: &str, label: &str) -> bool {
        self.add(B::button(label).icon(icon))
    }

    pub fn button_enabled(&mut self, enabled: bool, icon: &str, label: &str) -> bool {
        self.add(B::button(label).icon(icon).enabled(enabled))
    }

    pub fn primary(&mut self, label: &str, enabled: bool) -> bool {
        self.add(B::primary(label).enabled(enabled))
    }

    pub fn small(&mut self, label: &str) -> bool {
        self.add(B::small(label))
    }

    pub fn link(&mut self, label: &str) -> bool {
        self.add(B::link(label))
    }

    pub fn danger(&mut self, icon: &str, label: &str) -> bool {
        self.add(B::danger(label).icon(icon))
    }

    /// A "?" that explains on hover.
    pub fn help(&mut self, tip: &str) {
        let id = self.doc.id("help", tip);
        self.push(ItemSpec {
            kind: "help",
            id,
            tip: tip.into(),
            enabled: true,
            ..Default::default()
        });
    }

    fn toggle(
        &mut self,
        kind: &'static str,
        on: &mut bool,
        label: &str,
        name: &str,
        enabled: bool,
    ) -> bool {
        let id = self.doc.id(kind, name);
        let clicked = enabled && self.doc.take_click(&id);
        if clicked {
            *on = !*on;
        }
        let sub = if name != label {
            name.to_string()
        } else {
            String::new()
        };
        self.push(ItemSpec {
            kind,
            text: label.into(),
            sub,
            id,
            on: *on,
            enabled,
            ..Default::default()
        });
        clicked
    }

    /// A tick box known by another name (screen readers, tests) than its words.
    pub fn tick_named(&mut self, on: &mut bool, label: &str, name: &str, enabled: bool) -> bool {
        self.toggle("tick", on, label, name, enabled)
    }

    /// An on/off switch with its label. True when flipped.
    pub fn switch(&mut self, on: &mut bool, label: &str) -> bool {
        self.toggle("switch", on, label, label, true)
    }

    /// A switch whose label is beside it elsewhere (a setting's name).
    pub fn switch_named(&mut self, on: &mut bool, name: &str) -> bool {
        let id = self.doc.id("switch", name);
        let clicked = self.doc.take_click(&id);
        if clicked {
            *on = !*on;
        }
        self.push(ItemSpec {
            kind: "switch",
            text: String::new(),
            sub: name.into(),
            id,
            on: *on,
            enabled: true,
            ..Default::default()
        });
        // Its name for screen readers and tests.
        if let Some(last) = self.items.last_mut() {
            last.tip.clear();
        }
        clicked
    }

    pub fn switch_enabled(&mut self, on: &mut bool, label: &str, enabled: bool) -> bool {
        self.toggle("switch", on, label, label, enabled)
    }

    /// A tick box. True when ticked or unticked.
    pub fn tick(&mut self, on: &mut bool, label: &str) -> bool {
        self.toggle("tick", on, label, label, true)
    }

    pub fn tick_enabled(&mut self, on: &mut bool, label: &str, enabled: bool) -> bool {
        self.toggle("tick", on, label, label, enabled)
    }

    /// One choice of several. True when chosen.
    pub fn radio(&mut self, selected: bool, label: &str) -> bool {
        let id = self.doc.id("radio", label);
        let clicked = self.doc.take_click(&id);
        self.push(ItemSpec {
            kind: "radio",
            text: label.into(),
            id,
            on: selected,
            enabled: true,
            ..Default::default()
        });
        clicked
    }

    /// Buttons side by side, one lit. True when another was chosen.
    pub fn segmented(&mut self, name: &str, options: &[&str], selected: &mut usize) -> bool {
        let id = self.doc.id("segmented", name);
        let chosen = self.doc.take_choice(&id);
        let changed = matches!(chosen, Some(n) if n != *selected && n < options.len());
        if let Some(n) = chosen.filter(|n| *n < options.len()) {
            *selected = n;
        }
        self.push(ItemSpec {
            kind: "segmented",
            text: name.into(),
            id,
            value: selected.to_string(),
            options: options.iter().map(|s| s.to_string()).collect(),
            enabled: true,
            ..Default::default()
        });
        changed
    }

    /// A drop-down list. True when another was chosen.
    pub fn combo(&mut self, name: &str, options: &[String], selected: &mut usize) -> bool {
        self.combo_enabled(name, options, selected, true)
    }

    pub fn combo_enabled(
        &mut self,
        name: &str,
        options: &[String],
        selected: &mut usize,
        enabled: bool,
    ) -> bool {
        let id = self.doc.id("combo", name);
        let chosen = self.doc.take_choice(&id);
        let changed = matches!(chosen, Some(n) if n != *selected && n < options.len());
        if let Some(n) = chosen.filter(|n| *n < options.len()) {
            *selected = n;
        }
        self.push(ItemSpec {
            kind: "combo",
            text: name.into(),
            id,
            value: selected.to_string(),
            options: options.to_vec(),
            enabled,
            ..Default::default()
        });
        changed
    }

    /// A text field editing `value`. `name` is what it's called (for screen
    /// readers); `hint` shows while it's empty.
    pub fn input(&mut self, name: &str, value: &mut String, hint: &str) -> Typed {
        self.field(name, value, hint, 1, 0, false, true)
    }

    /// A field of a given width (logical pixels).
    pub fn input_width(&mut self, name: &str, value: &mut String, hint: &str, width: i32) -> Typed {
        self.field(name, value, hint, 1, width, false, true)
    }

    pub fn input_mono(&mut self, name: &str, value: &mut String, hint: &str) -> Typed {
        self.field(name, value, hint, 1, 0, true, true)
    }

    pub fn input_enabled(
        &mut self,
        name: &str,
        value: &mut String,
        hint: &str,
        enabled: bool,
    ) -> Typed {
        self.field(name, value, hint, 1, 0, false, enabled)
    }

    /// A field that takes the keyboard as soon as it shows (a search box).
    pub fn input_focused(&mut self, name: &str, value: &mut String, hint: &str) -> Typed {
        let t = self.field(name, value, hint, 1, 0, false, true);
        if let Some(last) = self.items.last_mut() {
            last.on = true;
        }
        t
    }

    /// A field of several lines.
    pub fn multiline(&mut self, name: &str, value: &mut String, hint: &str, lines: i32) -> Typed {
        self.field(name, value, hint, lines, 0, false, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn field(
        &mut self,
        name: &str,
        value: &mut String,
        hint: &str,
        lines: i32,
        width: i32,
        mono: bool,
        enabled: bool,
    ) -> Typed {
        let id = self.doc.id("input", name);
        let mut typed = Typed::default();
        if let Some(v) = self.doc.ev.edits.remove(&id) {
            if enabled && *value != v {
                *value = v;
                typed.changed = true;
            }
        }
        if self.doc.take_click(&format!("{id}#enter")) {
            typed.enter = true;
        }
        self.push(ItemSpec {
            kind: "input",
            text: name.into(),
            sub: hint.into(),
            id,
            value: value.clone(),
            style: if mono { "mono" } else { "" },
            fraction: lines as f32,
            size: width,
            enabled,
            ..Default::default()
        });
        typed
    }

    /// A number field. True when it changed.
    pub fn number<T>(&mut self, name: &str, value: &mut T, min: T, max: T) -> bool
    where
        T: Copy + PartialOrd + std::str::FromStr + ToString,
    {
        let mut s = value.to_string();
        let typed = self.field(name, &mut s, "", 1, 80, false, true);
        if typed.changed {
            if let Ok(n) = s.trim().parse::<T>() {
                let n = if n < min {
                    min
                } else if n > max {
                    max
                } else {
                    n
                };
                if n != *value {
                    *value = n;
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_mark_their_rows() {
        let mut ev = Events::default();
        let mut d = Doc::new("main", &mut ev, 800.0);
        d.text("before");
        d.card(|d| {
            d.heading("Checks");
            d.text("one");
            d.text("two");
        });
        d.card(|d| d.text("alone"));
        let mut rows = d.into_rows();
        // (The space after the last card stands as its own row.)
        assert_eq!(rows.pop().map(|r| r.kind), Some("space"));
        let parts: Vec<&str> = rows.iter().map(|r| r.card).collect();
        assert_eq!(parts, ["", "top", "mid", "bottom", "single"]);
        // The space between cards lands on the next card's first row.
        assert_eq!(rows[4].gap, 10);
    }

    #[test]
    fn a_card_inside_a_card_is_a_panel() {
        let mut ev = Events::default();
        let mut d = Doc::new("main", &mut ev, 800.0);
        d.card(|d| {
            d.text("outer");
            d.banner(WARNING, |d| {
                d.text("a");
                d.text("b");
            });
        });
        let mut rows = d.into_rows();
        rows.retain(|r| r.kind != "space");
        assert_eq!(
            rows.iter().map(|r| r.card).collect::<Vec<_>>(),
            ["top", "mid", "bottom"]
        );
        assert_eq!(
            rows.iter().map(|r| r.inset).collect::<Vec<_>>(),
            ["", "top", "bottom"]
        );
    }

    #[test]
    fn a_click_reaches_its_button_once() {
        let mut ev = Events::default();
        ev.click("main:button:Copy#2");
        let mut d = Doc::new("main", &mut ev, 800.0);
        let mut hits = Vec::new();
        d.row(|r| {
            hits.push(r.button("Copy"));
            hits.push(r.button("Copy"));
            hits.push(r.button("Copy"));
        });
        assert_eq!(hits, [false, true, false]);
    }

    #[test]
    fn typing_lands_in_the_field_and_switches_flip() {
        let mut ev = Events::default();
        ev.edits
            .insert("main:input:Run command".into(), "make run".into());
        let mut cmd = String::new();
        let mut d = Doc::new("main", &mut ev, 800.0);
        let mut typed = Typed::default();
        d.row(|r| typed = r.input("Run command", &mut cmd, "e.g. cargo run"));
        assert!(typed.changed);
        assert_eq!(cmd, "make run");
        drop(d);
        let mut on = false;
        ev.click("main:switch:Dark theme");
        let mut d = Doc::new("main", &mut ev, 800.0);
        assert!(d.setting_switch(&mut on, "Dark theme", ""));
        assert!(on);
    }

    #[test]
    fn choices_carry_their_index() {
        let mut ev = Events::default();
        ev.click("main:segmented:Theme=2");
        let mut d = Doc::new("main", &mut ev, 800.0);
        let mut sel = 0;
        let mut changed = false;
        d.row(|r| changed = r.segmented("Theme", &["Follow", "Light", "Dark"], &mut sel));
        assert!(changed);
        assert_eq!(sel, 2);
    }
}
