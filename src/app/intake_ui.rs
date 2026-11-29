// SPDX-License-Identifier: GPL-3.0-or-later
//! More ways to get a zip in than dropping it: pasting one copied in the
//! file manager (Ctrl+V), and new zips noticed in your Downloads folder.
use super::*;
use std::collections::{HashMap, HashSet};

/// How often the watched folder is looked at.
const EVERY: Duration = Duration::from_secs(3);
/// How often the background thread wakes (for zips handed over by another
/// launch of StowLock).
const TICK: Duration = Duration::from_secs(1);

/// What the window wants watched: (watching on, folder from Settings, empty
/// for Downloads). The background thread reads it; the window changes it
/// only when Settings change.
pub(super) type WatchWant = Arc<Mutex<(bool, String)>>;

/// The watched folder and what's been seen in it (kept by the background
/// thread, not the window).
#[derive(Default)]
pub(super) struct Watcher {
    dir: Option<PathBuf>,
    /// Zips seen (already there, offered, or dismissed): never offered again.
    seen: HashSet<PathBuf>,
    /// Sizes from the last look: a zip is offered once its size stops
    /// changing (the download has finished).
    sizes: HashMap<PathBuf, u64>,
}

impl Watcher {
    /// Look in `dir` once; returns the zips that just finished downloading.
    fn look(&mut self, dir: Option<&Path>, check: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
        let Some(dir) = dir else {
            *self = Watcher::default();
            return Vec::new();
        };
        if self.dir.as_deref() != Some(dir) {
            // A new folder: what's already there isn't new.
            *self = Watcher {
                dir: Some(dir.to_path_buf()),
                seen: zips_in(dir).into_iter().map(|(p, _)| p).collect(),
                ..Default::default()
            };
            return Vec::new();
        }
        let mut found = Vec::new();
        let mut sizes = HashMap::new();
        for (p, size) in zips_in(dir) {
            if self.seen.contains(&p) {
                continue;
            }
            // Same size as last time, and not empty: the download is done.
            if size > 0 && self.sizes.get(&p) == Some(&size) {
                self.seen.insert(p.clone());
                if check(&p) {
                    found.push(p);
                }
            } else {
                sizes.insert(p, size);
            }
        }
        self.sizes = sizes;
        found
    }
}

/// The folder to watch, if watching is on and it exists.
fn watched_dir(on: bool, folder: &str) -> Option<PathBuf> {
    if !on {
        return None;
    }
    let d = if folder.trim().is_empty() {
        dirs::download_dir()
    } else {
        Some(util::expand_tilde(folder.trim()))
    };
    d.filter(|d| d.is_dir())
}

/// Start the thread that picks up zips handed over by another launch and
/// new zips in the watched folder. It wakes the window only when it finds
/// one, so an idle StowLock doesn't redraw, and it stops when the window's
/// `want` is dropped.
pub(super) fn start_watcher(
    paths: AppPaths,
    want: &WatchWant,
    tx: Sender<Msg>,
    ctx: egui::Context,
) {
    let want = Arc::downgrade(want);
    let _ = std::thread::Builder::new()
        .name("stowlock-watch".into())
        .spawn(move || {
            let mut w = Watcher::default();
            let mut last: Option<Instant> = None;
            loop {
                let Some(want) = want.upgrade() else { return };
                let pending = instance::take_pending(&paths);
                if !pending.is_empty() {
                    App::send(&tx, &ctx, Msg::Pending(pending));
                }
                if last.is_none_or(|t| t.elapsed() >= EVERY) {
                    last = Some(Instant::now());
                    let (on, folder) = want.lock().map(|g| g.clone()).unwrap_or_default();
                    drop(want);
                    let dir = watched_dir(on, &folder);
                    let found = w.look(dir.as_deref(), |p| crate::zipinfo::problem(p).is_none());
                    if !found.is_empty() {
                        App::send(&tx, &ctx, Msg::Offers(found));
                    }
                } else {
                    drop(want);
                }
                std::thread::sleep(TICK);
            }
        });
}

/// The zips named in pasted text: file:// links or plain paths, one per
/// line (how file managers put copied files on the clipboard).
pub(super) fn zips_in_text(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let p = match l.strip_prefix("file://") {
                // file://host/path: only this computer's files.
                Some(rest) => {
                    let path = rest.strip_prefix("localhost").unwrap_or(rest);
                    if !path.starts_with('/') {
                        return None;
                    }
                    percent_decode(path)
                }
                None if l.starts_with('/') => l.to_string(),
                None => return None,
            };
            let p = PathBuf::from(p);
            let zip = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip"));
            (zip && p.is_file()).then_some(p)
        })
        .collect()
}

/// "%20" → " " (file links escape spaces and other characters).
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The files copied in the file manager, read with the desktop's own
/// clipboard tool (for when the clipboard has no text for them).
fn clipboard_files() -> Vec<PathBuf> {
    // The clipboard's own file list first (what file managers put there).
    if let Ok(list) = arboard::Clipboard::new().and_then(|mut c| c.get().file_list()) {
        let zips: Vec<PathBuf> = list
            .into_iter()
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")))
            .collect();
        if !zips.is_empty() {
            return zips;
        }
    }
    let quick = proc::Opts::default_timeout().with_timeout(5);
    let tries: [(&str, &[&str], bool); 3] = [
        (
            "wl-paste",
            &["--no-newline", "--type", "text/uri-list"],
            std::env::var_os("WAYLAND_DISPLAY").is_some(),
        ),
        (
            "xclip",
            &["-selection", "clipboard", "-t", "text/uri-list", "-o"],
            std::env::var_os("DISPLAY").is_some(),
        ),
        (
            "xsel",
            &["--clipboard", "--output"],
            std::env::var_os("DISPLAY").is_some(),
        ),
    ];
    for (tool, args, usable) in tries {
        if !usable || proc::which(tool).is_none() {
            continue;
        }
        let o = proc::run(tool, args, &quick);
        if o.ok() {
            let found = zips_in_text(&o.stdout);
            if !found.is_empty() {
                return found;
            }
        }
    }
    Vec::new()
}

impl App {
    /// Ctrl+V with a zip copied in the file manager loads it (each copied
    /// zip its own row). Not while you're typing in a field.
    pub(super) fn paste_zips(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || self.palette.is_some() {
            return;
        }
        // Ctrl+V arrives as the clipboard's text (file managers put copied
        // files' links there as text too).
        let pasted = ctx.input(|i| {
            let mut text = String::new();
            for e in &i.events {
                if let egui::Event::Paste(t) = e {
                    text.push_str(t);
                    text.push('\n');
                }
            }
            text
        });
        let zips = zips_in_text(&pasted);
        if !zips.is_empty() {
            for z in zips {
                self.load_zip(z);
            }
            return;
        }
        if !pasted.trim().is_empty() {
            // Text without a zip path in it (just file names, say): the
            // clipboard's own file list may still have them.
            self.spawn_bg(|| Msg::Picked(clipboard_files()));
        }
    }

    /// Tell the background watcher when Settings change what to watch.
    pub(super) fn watch_downloads(&mut self) {
        let on = self.config.watch_downloads;
        if !on && !self.offers.is_empty() {
            self.offers.clear();
        }
        if let Ok(mut g) = self.watch_want.lock() {
            if g.0 != on || g.1 != self.config.watch_folder {
                *g = (on, self.config.watch_folder.clone());
            }
        }
    }

    /// New zips from the watcher: offered unless already in the list.
    pub(super) fn take_offers(&mut self, found: Vec<PathBuf>) {
        if !self.config.watch_downloads {
            return;
        }
        let loaded: Vec<PathBuf> = std::iter::once(&self.session)
            .chain(self.parked.iter().map(|s| &s.session))
            .filter_map(|s| s.zip.clone())
            .collect();
        for z in found {
            if !loaded.contains(&z) && !self.offers.contains(&z) {
                self.offers.push(z);
            }
        }
    }

    /// "New zip in Downloads: … · Load · Not now".
    pub(super) fn downloads_banner(&mut self, ui: &mut egui::Ui) {
        if self.offers.is_empty() {
            return;
        }
        let offers = self.offers.clone();
        // "Downloads" for the Downloads folder, else where it is (~/dl).
        let folder = match offers[0].parent() {
            Some(d) if Some(d) == dirs::download_dir().as_deref() => "Downloads".to_string(),
            Some(d) => util::tilde(d),
            None => "Downloads".into(),
        };
        let mut load: Option<PathBuf> = None;
        let mut dismiss: Option<PathBuf> = None;
        ui::slim_banner(ui, ACCENT(), |ui| {
            for z in offers.iter().take(3) {
                let name = z
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.label(ui::semibold(format!("New in {folder}"), ui::BODY).color(ACCENT()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui::named(ui::small_btn(ui, "Not now"), &format!("Not now: {name}"))
                            .clicked()
                        {
                            dismiss = Some(z.clone());
                        }
                        if ui::named(ui::small_btn(ui, "Load"), &format!("Load {name}")).clicked() {
                            load = Some(z.clone());
                        }
                        ui.add(egui::Label::new(ui::mono(&name).size(ui::SMALL)).truncate());
                    });
                });
            }
            if offers.len() > 3 {
                ui.label(ui::muted(format!("and {} more", offers.len() - 3)));
            }
        });
        if let Some(z) = dismiss {
            self.offers.retain(|o| *o != z);
        }
        if let Some(z) = load {
            self.offers.retain(|o| *o != z);
            self.tab = Tab::Stage;
            self.load_zip(z);
        }
    }
}

/// The zips in a folder (not in sub-folders) and their sizes. Partial
/// downloads (.part, .crdownload) end in something else, so they're left out.
fn zips_in(dir: &Path) -> Vec<(PathBuf, u64)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let zip = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip"));
            let meta = e.metadata().ok()?;
            (zip && meta.is_file()).then_some((p, meta.len()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_zips_are_read_from_pasted_text() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("My App 1.0.zip");
        let b = d.path().join("other.zip");
        std::fs::write(&a, b"PK").unwrap();
        std::fs::write(&b, b"PK").unwrap();
        std::fs::write(d.path().join("notes.txt"), b"x").unwrap();
        let text = format!(
            "file://{}\r\nfile://localhost{}\n{}\nfile://{}/notes.txt\nhttps://example.com/x.zip\nfile://elsewhere/x.zip\n",
            a.display().to_string().replace(' ', "%20"),
            b.display(),
            a.display(),
            d.path().display()
        );
        assert_eq!(zips_in_text(&text), vec![a.clone(), b.clone(), a]);
        assert!(zips_in_text("just some words").is_empty());
        assert_eq!(percent_decode("a%20b%2"), "a b%2");
    }

    #[test]
    fn a_finished_download_is_offered_once() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("old.zip"), b"PK").unwrap();
        let mut w = Watcher::default();
        let look = |w: &mut Watcher| w.look(Some(d.path()), |_| true);
        assert!(look(&mut w).is_empty(), "what's already there isn't new");
        // Still downloading: in the folder, size changing.
        let new = d.path().join("cachyplay-v0.2.0.zip");
        std::fs::write(&new, b"PK partial").unwrap();
        assert!(look(&mut w).is_empty(), "not until its size settles");
        assert_eq!(look(&mut w), vec![new]);
        assert!(look(&mut w).is_empty(), "offered once");
        assert!(w.look(None, |_| true).is_empty());
        assert!(w.dir.is_none(), "watching off forgets the folder");
        assert!(watched_dir(false, "").is_none());
    }
}
