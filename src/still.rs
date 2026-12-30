// SPDX-License-Identifier: GPL-3.0-or-later
//! For the picture tests only: the screens drawn with nothing in them that
//! changes from run to run (times, folders, the version), and a comparison
//! with the pictures kept in tests/screens.

use crate::doc::RowSpec;
use crate::gui::Screen;
use std::path::{Path, PathBuf};

thread_local! {
    pub static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn steady(s: &mut String) {
    if s.is_empty() {
        return;
    }
    let rules = [
        // Folders of this run.
        (crate::re!(r"/tmp/\.tmp\w+"), "/home/me"),
        // Times of day, days and lengths of time.
        (crate::re!(r"\b\d{1,2}:\d\d [AP]M\b"), "9:41 AM"),
        (
            crate::re!(r"\b(\d+ min )?\d+(\.\d+)? (s|ms)\b|\b\d+ min\b"),
            "5 s",
        ),
        (crate::re!(r"\b\d{1,2}:\d\d\b( left)?"), "1:23$1"),
        (
            crate::re!(r"\b(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)\w* \d{1,2}(, \d{4})?"),
            "Jan 1",
        ),
        (
            crate::re!(r"\b(Mon|Tues|Wednes|Thurs|Fri|Satur|Sun)day\b"),
            "Monday",
        ),
        (
            crate::re!(r"\bv?\d+\.\d+\.\d+-beta\.\d+\b"),
            "v1.2.3-beta.4",
        ),
    ];
    for (re, with) in rules {
        if re.is_match(s) {
            *s = re.replace_all(s, with).into_owned();
        }
    }
}

fn rows(rows: &mut [RowSpec]) {
    for r in rows {
        steady(&mut r.text);
        steady(&mut r.sub);
        steady(&mut r.value);
        for i in &mut r.items {
            steady(&mut i.text);
            steady(&mut i.sub);
            steady(&mut i.value);
        }
    }
}

/// Take out what changes from run to run, while `ON`.
pub fn screen(s: &mut Screen) {
    if !ON.get() {
        return;
    }
    steady(&mut s.version);
    for region in [
        &mut s.side,
        &mut s.side_bottom,
        &mut s.main,
        &mut s.subnav,
        &mut s.aside,
        &mut s.bar,
        &mut s.notice,
    ] {
        rows(region);
    }
    if let Some(m) = &mut s.modal {
        rows(&mut m.rows);
    }
}

/// Half the size (each dot the average of four), as the kept pictures are:
/// small files, and an edge drawn a hair differently doesn't count.
fn half(rgba: &[u8], w: usize, h: usize) -> (Vec<u8>, u32, u32) {
    let (hw, hh) = (w / 2, h / 2);
    let mut out = Vec::with_capacity(hw * hh * 3);
    for y in 0..hh {
        for x in 0..hw {
            for c in 0..3 {
                let at =
                    |dx: usize, dy: usize| u32::from(rgba[((y * 2 + dy) * w + x * 2 + dx) * 4 + c]);
                out.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8);
            }
        }
    }
    (out, hw as u32, hh as u32)
}

fn save(path: &Path, rgb: &[u8], w: u32, h: u32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut e = png::Encoder::new(std::fs::File::create(path).unwrap(), w, h);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::High);
    e.write_header().unwrap().write_image_data(rgb).unwrap();
}

fn load(path: &Path) -> Option<(Vec<u8>, u32, u32)> {
    let f = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut r = png::Decoder::new(f).read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let i = r.next_frame(&mut buf).ok()?;
    buf.truncate(i.buffer_size());
    Some((buf, i.width, i.height))
}

/// How many dots differ enough to see, and the box they're in.
pub fn difference(a: &[u8], b: &[u8], w: u32) -> (usize, [usize; 4]) {
    let (mut n, mut area) = (0, [usize::MAX, usize::MAX, 0, 0]);
    for (i, (p, q)) in a.chunks(3).zip(b.chunks(3)).enumerate() {
        if p.iter().zip(q).any(|(x, y)| x.abs_diff(*y) > 28) {
            n += 1;
            let (x, y) = (i % w as usize, i / w as usize);
            area = [
                area[0].min(x),
                area[1].min(y),
                area[2].max(x),
                area[3].max(y),
            ];
        }
    }
    (n, area)
}

/// Compare a drawn screen with the kept one, or keep it (`update`). What's
/// wrong, if anything; the difference is saved beside the drawn screens.
pub fn compare(
    folder: &str,
    name: &str,
    rgba: &[u8],
    w: u32,
    h: u32,
    update: bool,
) -> Option<String> {
    let kept = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/screens")
        .join(folder)
        .join(format!("{name}.png"));
    let (now, hw, hh) = half(rgba, w as usize, h as usize);
    if update {
        save(&kept, &now, hw, hh);
        return None;
    }
    let Some((was, kw, kh)) = load(&kept) else {
        return Some(format!("{name}: no kept picture"));
    };
    if (kw, kh) != (hw, hh) {
        return Some(format!("{name}: a different size"));
    }
    let (n, [x0, y0, x1, y1]) = difference(&was, &now, hw);
    // A few stray dots (another machine's rounding) aren't a change.
    if n <= 6 {
        return None;
    }
    let mut both = now;
    for (p, q) in both.chunks_mut(3).zip(was.chunks(3)) {
        if p.iter().zip(q).any(|(x, y)| x.abs_diff(*y) > 28) {
            p.copy_from_slice(&[255, 0, 255]);
        }
    }
    let to = PathBuf::from(format!("/tmp/stowlock-screens/changed-{folder}-{name}.png"));
    save(&to, &both, hw, hh);
    Some(format!(
        "{name}: {n} dots changed, from ({}, {}) to ({}, {})",
        x0 * 2,
        y0 * 2,
        x1 * 2,
        y1 * 2
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_light_out_of_line_is_noticed() {
        let (w, h) = (100usize, 60usize);
        let draw = |left: usize| {
            let mut v = vec![10u8; w * h * 4];
            for y in 20..32 {
                for x in left..left + 12 {
                    v[(y * w + x) * 4 + 1] = 220;
                }
            }
            half(&v, w, h).0
        };
        assert_eq!(difference(&draw(20), &draw(20), 50).0, 0);
        let (n, area) = difference(&draw(20), &draw(26), 50);
        assert!(n > 6, "{n}");
        assert_eq!(area, [10, 10, 18, 15]);
    }

    #[test]
    fn what_changes_each_run_is_taken_out() {
        let f = |s: &str| {
            let mut s = s.to_string();
            steady(&mut s);
            s
        };
        assert_eq!(f("saved today 11:53 AM"), f("saved today 7:02 PM"));
        assert_eq!(f("1 passed · 605 ms"), f("1 passed · 1.2 s"));
        assert_eq!(f("/tmp/.tmp4jUrP1/ws/app"), "/home/me/ws/app");
        assert_eq!(f("v0.6.0-beta.24"), f("v0.7.0-beta.1"));
        assert_eq!(f("Ready to push"), "Ready to push");
    }
}
