// SPDX-License-Identifier: GPL-3.0-or-later
//! More ways to get a zip in than dropping it: pasting one copied in the
//! file manager (Ctrl+V), and new zips noticed in your Downloads folder.
use super::*;
use std::collections::{HashMap, HashSet};

/// How often the watched folder is looked at.
const EVERY: Duration = Duration::from_secs(3);

/// The watched folder and what's been seen in it.
#[derive(Default)]
pub(super) struct Watcher {
    dir: Option<PathBuf>,
    /// Zips seen (already there, offered, or dismissed): never offered again.
    seen: HashSet<PathBuf>,
    /// Sizes from the last look: a zip is offered once its size stops
    /// changing (the download has finished).
    sizes: HashMap<PathBuf, u64>,
    last: Option<Instant>,
    /// New zips to offer.
    pub offers: Vec<PathBuf>,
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

    /// Look in the watched folder for new zips, now and then.
    pub(super) fn watch_downloads(&mut self) {
        if !self.config.watch_downloads {
            self.watcher.offers.clear();
            return;
        }
        let dir = if self.config.watch_folder.trim().is_empty() {
            dirs::download_dir()
        } else {
            Some(util::expand_tilde(self.config.watch_folder.trim()))
        };
        let Some(dir) = dir.filter(|d| d.is_dir()) else {
            return;
        };
        let w = &mut self.watcher;
        if w.dir.as_ref() != Some(&dir) {
            // A new folder: what's already there isn't new.
            *w = Watcher {
                dir: Some(dir.clone()),
                seen: zips_in(&dir).into_iter().map(|(p, _)| p).collect(),
                ..Default::default()
            };
            w.last = Some(Instant::now());
            return;
        }
        if w.last.is_some_and(|t| t.elapsed() < EVERY) {
            return;
        }
        w.last = Some(Instant::now());
        let now = zips_in(&dir);
        let mut sizes = HashMap::new();
        for (p, size) in now {
            if w.seen.contains(&p) {
                continue;
            }
            // Same size as last time, and not empty: the download is done.
            if size > 0 && w.sizes.get(&p) == Some(&size) {
                w.seen.insert(p.clone());
                if crate::zipinfo::problem(&p).is_none() {
                    w.offers.push(p);
                }
            } else {
                sizes.insert(p, size);
            }
        }
        w.sizes = sizes;
        // Zips already in the list aren't offered.
        let loaded: Vec<PathBuf> = std::iter::once(&self.session)
            .chain(self.parked.iter().map(|s| &s.session))
            .filter_map(|s| s.zip.clone())
            .collect();
        self.watcher
            .offers
            .retain(|o| o.exists() && !loaded.contains(o));
    }

    /// "New zip in Downloads: … · Load · Not now".
    pub(super) fn downloads_banner(&mut self, ui: &mut egui::Ui) {
        if self.watcher.offers.is_empty() {
            return;
        }
        let offers = self.watcher.offers.clone();
        let folder = self
            .watcher
            .dir
            .as_ref()
            .and_then(|d| d.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Downloads".into());
        let mut load: Option<PathBuf> = None;
        let mut dismiss: Option<PathBuf> = None;
        ui::banner(ui, ACCENT(), |ui| {
            for z in offers.iter().take(3) {
                let name = z
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(ui::icon::UPLOAD).color(ACCENT()));
                    ui.label(ui::semibold(format!("New zip in {folder}:"), 13.5));
                    ui.add(egui::Label::new(ui::mono(&name).size(13.0)).truncate());
                    if ui::named(ui.small_button("Load"), &format!("Load {name}")).clicked() {
                        load = Some(z.clone());
                    }
                    if ui::named(ui.small_button("Not now"), &format!("Not now: {name}")).clicked()
                    {
                        dismiss = Some(z.clone());
                    }
                });
            }
            if offers.len() > 3 {
                ui.label(ui::muted(format!("and {} more", offers.len() - 3)));
            }
        });
        if let Some(z) = dismiss {
            self.watcher.offers.retain(|o| *o != z);
        }
        if let Some(z) = load {
            self.watcher.offers.retain(|o| *o != z);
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
        let mut w = Watcher {
            dir: Some(d.path().to_path_buf()),
            seen: zips_in(d.path()).into_iter().map(|(p, _)| p).collect(),
            ..Default::default()
        };
        // Still downloading: in the folder, size changing.
        let new = d.path().join("cachyplay-v0.2.0.zip");
        std::fs::write(&new, b"PK partial").unwrap();
        let look = |w: &mut Watcher| {
            let mut sizes = HashMap::new();
            for (p, size) in zips_in(d.path()) {
                if w.seen.contains(&p) {
                    continue;
                }
                if size > 0 && w.sizes.get(&p) == Some(&size) {
                    w.seen.insert(p.clone());
                    w.offers.push(p);
                } else {
                    sizes.insert(p, size);
                }
            }
            w.sizes = sizes;
        };
        look(&mut w);
        assert!(w.offers.is_empty(), "not until its size settles");
        look(&mut w);
        assert_eq!(w.offers, vec![new]);
        look(&mut w);
        assert_eq!(w.offers.len(), 1, "offered once");
    }
}
