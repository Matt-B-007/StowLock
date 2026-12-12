# StowLock roadmap

Planned work, not started yet. Done items move to CHANGELOG.md.

Nothing is planned right now: everything that was on this list went into
0.6.0-beta.8 (see CHANGELOG.md).

## Decided against

- GitHub without `gh`: StowLock keeps using the GitHub CLI for sign-in, repos,
  releases and builds. (Its own sign-in would need a registered GitHub OAuth
  App, for little gain.)
- Opening links and folders without `xdg-open`: the Rust crates for it run
  `xdg-open` themselves on Linux, so nothing would be gained.

## Staying as they are

- `git`: on every developer's machine, and pushing with Rust's git libraries
  is still the weak spot.
- `minisign`: StowLock installs it for signing your projects' releases, and
  the release workflow signs with it. (StowLock's own updates are checked in
  Rust, with minisign-verify.)
- `kdialog` / `zenity`: only for the yes/no questions asked when the window
  can't open (rolling back from a terminal, say).
- `bwrap`, `podman`, `pacman`, `rustup`, `npm`: the tools the checks run with.
- `install.sh`: run before anything is installed, so it stays shell.
- `assets/blender/render.py`: Blender only runs Python; not part of the app.
- `tests/samples/`: other languages on purpose, to test the checks.
