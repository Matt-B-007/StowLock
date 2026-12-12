// SPDX-License-Identifier: GPL-3.0-or-later
//! GitHub's fonts for the checks: the same text widths as GitHub's machines.

use super::*;

/// A font GitHub's Ubuntu machine also has: DejaVu Sans, Serif and Mono
/// (fonts-dejavu-core), Liberation (fonts-liberation) and Noto Color Emoji
/// (fonts-noto-color-emoji).
pub(super) fn github_runner_font(name: &str) -> bool {
    let ttf = name.ends_with(".ttf");
    (ttf && name.starts_with("DejaVu") && !name.contains("Math"))
        || (ttf && name.starts_with("Liberation"))
        || name.starts_with("NotoColorEmoji")
}

/// The fonts on this computer that GitHub's Ubuntu machine has too.
pub(super) fn dejavu_fonts(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(d) = dirs.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(github_runner_font)
            {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Are the DejaVu fonts installed (for the tools list)?
pub fn has_dejavu(root: &Path) -> bool {
    dejavu_fonts(root).iter().any(|f| {
        f.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("DejaVu"))
    })
}

/// A fontconfig file that offers only DejaVu, like GitHub's machine. Fonts a
/// project bundles still work when the app loads them itself (as it must on
/// GitHub too). None when DejaVu isn't installed (pacman: ttf-dejavu).
pub(super) fn github_fonts_conf(dir: &Path, env: &TestEnv, system_fonts: &Path) -> Option<PathBuf> {
    if !has_dejavu(system_fonts) {
        return None;
    }
    let fonts = dejavu_fonts(system_fonts);
    let base = match &env.build_cache {
        Some(c) => c.join("stowlock-fonts"),
        None => python_env_dir(dir, env, "fonts").with_extension("fonts"),
    };
    let only = base.join("dejavu");
    let _ = std::fs::remove_dir_all(&only);
    std::fs::create_dir_all(&only).ok()?;
    for f in &fonts {
        let _ = std::os::unix::fs::symlink(f, only.join(f.file_name()?));
    }
    let conf = base.join("fonts.conf");
    let text = format!(
        // Any family it doesn't have falls back to DejaVu Sans, as on Ubuntu.
        "<?xml version=\"1.0\"?>\n<!DOCTYPE fontconfig SYSTEM \"fonts.dtd\">\n<fontconfig>\n  <dir>{}</dir>\n  <cachedir>{}</cachedir>\n  <match target=\"pattern\"><edit name=\"family\" mode=\"append_last\"><string>sans-serif</string></edit></match>\n  <alias><family>sans-serif</family><prefer><family>DejaVu Sans</family></prefer></alias>\n  <alias><family>serif</family><prefer><family>DejaVu Serif</family></prefer></alias>\n  <alias><family>monospace</family><prefer><family>DejaVu Sans Mono</family></prefer></alias>\n</fontconfig>\n",
        only.display(),
        base.join("cache").display()
    );
    std::fs::write(&conf, text).ok()?;
    Some(conf)
}
