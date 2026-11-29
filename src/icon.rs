// SPDX-License-Identifier: GPL-3.0-or-later
//! The window icon, drawn in code from the same shapes as
//! `assets/stowlock.svg` (so no image libraries are needed).

/// The lock's body: a deeper emerald, so the lid still reads apart from it.
const BODY: [u8; 3] = [0x05, 0x96, 0x69];
const EMERALD: [u8; 3] = [0x34, 0xD3, 0x99];
/// The lock is drawn larger than in the 256-px design's own coordinates, so
/// with no tile behind it, it fills the square (about 88 % of its width).
const SCALE: f32 = 1.28;

fn in_rrect(x: f32, y: f32, rx: f32, ry: f32, w: f32, h: f32, r: f32) -> bool {
    if x < rx || x > rx + w || y < ry || y > ry + h {
        return false;
    }
    let cx = x.clamp(rx + r, rx + w - r);
    let cy = y.clamp(ry + r, ry + h - r);
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

/// The keyhole: bold enough to still read at 16 px.
fn in_keyhole(x: f32, y: f32) -> bool {
    if (x - 128.0).powi(2) + (y - 150.0).powi(2) <= 24.0f32.powi(2) {
        return true;
    }
    // Stem 114,158 → 142,158 → 150,196 → 106,196.
    if (158.0..=196.0).contains(&y) {
        let t = (y - 158.0) / 38.0;
        return x >= 114.0 - 8.0 * t && x <= 142.0 + 8.0 * t;
    }
    false
}

/// Colour at a point in the 256×256 icon (same shapes as
/// `assets/stowlock.svg`), or None for transparent: there's no background,
/// and the gap under the lid and the keyhole are holes.
fn sample(x: f32, y: f32) -> Option<[u8; 3]> {
    // Back to the design's own coordinates (the lock is centred and scaled up).
    let x = (x - 128.0) / SCALE + 128.0;
    let y = (y - 128.0) / SCALE + 130.0;
    if !in_rrect(x, y, 40.0, 44.0, 176.0, 172.0, 28.0) {
        return None;
    }
    if y < 96.0 {
        return Some(EMERALD);
    }
    if y < 108.0 || in_keyhole(x, y) {
        return None;
    }
    Some(BODY)
}

/// RGBA pixels at the given square size.
pub fn rgba(size: u32) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    let scale = 256.0 / size as f32;
    const SS: u32 = 4;
    for py in 0..size {
        for px in 0..size {
            let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) * scale;
                    if let Some(c) = sample(x, y) {
                        r += c[0] as u32;
                        g += c[1] as u32;
                        b += c[2] as u32;
                        a += 255;
                    }
                }
            }
            let n = SS * SS;
            let covered = a / 255;
            let i = ((py * size + px) * 4) as usize;
            if let (Some(rr), Some(gg), Some(bb)) = (
                r.checked_div(covered),
                g.checked_div(covered),
                b.checked_div(covered),
            ) {
                out[i] = rr as u8;
                out[i + 1] = gg as u8;
                out[i + 2] = bb as u8;
            }
            out[i + 3] = (a / n) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_expected_colours() {
        let px = rgba(256);
        let at = |x: usize, y: usize| &px[(y * 256 + x) * 4..(y * 256 + x) * 4 + 4];
        assert_eq!(&at(128, 40)[..3], &EMERALD, "lid");
        assert_eq!(&at(60, 190)[..3], &BODY, "body");
        assert_eq!(at(128, 152)[3], 0, "the keyhole is a hole");
        assert_eq!(at(128, 98)[3], 0, "the gap under the lid is a hole");
        assert_eq!(at(1, 1)[3], 0, "no background");
        assert_eq!(at(128, 3)[3], 0, "a thin margin at the top");
        // It fills the square: lock at 16 px in from each side, not 40.
        assert_eq!(at(20, 190)[3], 255, "the lock reaches near the edge");
    }

    /// Writes previews at 16, 32 and 128 px when STOWLOCK_ICON_PREVIEW names
    /// a folder (raw RGBA; used to check the icon still reads when small).
    #[test]
    fn previews_when_asked() {
        if let Ok(dir) = std::env::var("STOWLOCK_ICON_PREVIEW") {
            for size in [16, 32, 128] {
                std::fs::write(format!("{dir}/icon-{size}.rgba"), rgba(size)).unwrap();
            }
        }
    }
}
