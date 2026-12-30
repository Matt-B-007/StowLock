# Changelog

All notable changes to StowLock. When StowLock pushes a release, the section
for that version becomes the GitHub release notes and the "What's new" text in
the update notice.

## [0.7.0-beta.2] - 2026-12-30

### Fixed
- One of the tests for the new Projects page let this computer's real GitHub sign-in in, so it failed when that was looked up quickly. The app itself is the same as beta.1.

## [0.7.0-beta.1] - 2026-12-30

Fewer places to look, and failures that say why.

### Changed
- **StowLock opens on Projects, and it's home.** What you're working on is at the top, in the order you added it, each with its next step. Everything else in your workspace is below, newest push first, with a place to drop a zip at the bottom.
- **Stage is now each project's own page.** Open one from the list; "‹ Projects" at the top goes back. Opening a project no longer starts its checks: "Run the checks" is at the bottom right. Its steps, cards, bottom bar and buttons are the same as before.
- **The sidebar is Projects and Settings.** Health joins them only while something needs looking at (it's always in Settings › Help and Ctrl+K). The number beside Projects is how many other projects need you.
- **History is now on each project's page,** as its Releases. Every project's together are under All releases, on Projects.
- Saved earlier attempts are one line on Projects until you open them.
- Ctrl+1 is Projects and Ctrl+2 the open project (they were the other way round). The tour shows the new places.

### Added
- **A failure says why, in plain words,** when what it printed is clear: a missing package or command, one failed test by name, a full disk, no connection, a time limit, code that doesn't compile or needs formatting. When it isn't clear, or several jobs or tests failed, it says what failed, as before.
- **Which jobs passed and which didn't,** on a line of their own, for the checks here and GitHub's build.
- **Tries:** a failure lists the project's last checks and builds with how many problems each had, so you can see them go down. The last 20 are kept for each project, on this computer only.
- `cargo xtask screens` compares every drawn screen with its picture in tests/screens, so something out of line is noticed.

### Fixed
- When GitHub's build failed, the jobs shown could be from a moment before it did.
- In a small window, the lines of All releases were squeezed until the time stood on end.

## [0.6.0-beta.24] - 2026-12-29

Less to read.

### Changed
- **A failed check has three buttons:** Load a fixed zip, Re-check and More. Under More: Re-check only the failed job, Open folder, Copy output, Bug report and Push anyway (which stays in sight once it's ticked). The advice is two sentences, and what the headline already says isn't repeated.
- **A failed GitHub build too:** Re-run on GitHub, View the build and More. Deleting the release, Keep it and Check again are under More.
- **One word for one thing.** A zip is always loaded ("Load a zip", where some buttons said Add, Choose or Open). A project you already have is always "Open on Stage" (Projects said Load, Stage said Open). GitHub pages are always "View on GitHub" and "View the build".
- **Settings has a Notifications section** with the desktop notifications and the ready to push pop-up, which were under Updates and under Checks › Advanced.

### Fixed
- **The fix prompt for a failed GitHub build left out the name of a missing package.** It now has it (makepkg, pacman, apt, dnf and pkg-config), and so does the failure card. The prompt also no longer says that StowLock's own checks failed, and leaves out GitHub's job names and times on every line.
- The light beside your account at the bottom left lines up with the icons above it, and your name with their words.

## [0.6.0-beta.23] - 2026-12-29

A page that stays still.

### Changed
- **The main button is always at the bottom right**, and it's always the next thing to do: Run the checks, Push, Copy for AI, Re-check, Load a fixed zip, Finish the release, Add another zip. The cards above have no main button of their own any more; Push moved out of the Ready card. While something runs, Push is already there, greyed out.
- **Projects keep the order you added them.** The list no longer moves the ones that need you to the top; if one of those is out of sight, "See all" says so.
- **The same five steps from start to finish:** Zip, Where it goes, Check, Review, GitHub. The last one used to change its name or disappear partway through.
- "Goes to" is always the first line, and what was unpacked and Try it first are one line each. Nothing on the page moves while the checks run.
- **The first run opens a simple page** with one button, Sign in with GitHub (or Install missing tools first), instead of the whole Settings page. "Not now" lets you look around. The account link in the sidebar goes straight to the GitHub account settings.

### Fixed
- **The AUR package asked for `gcc-libs`,** which Arch has split up and is removing. GitHub's Arch build failed on it. It now asks for `libgcc`, the only part StowLock uses.
- **A late click can't push by accident.** Cancel is never where Push turns up, and Push (and Ctrl+Enter) waits a second after the checks finish.
- Buttons no longer spill out of a small window when a project has a long name.

## [0.6.0-beta.22] - 2026-12-29

### Fixed
- **A possible secret was a dead end.** With passing tests, Stage said only "Can't push yet: 1 possible secret found"; the file, and the Not a secret button, were in a folded row that said "1 passed". Now a red card at the top names the file and line, with Not a secret, Load a fixed zip, Open folder and Re-check. The list says "Possible secret found" (it said "Checks failed"), and the Check step is marked failed (it had a tick).
- **A failed GitHub build looked like a success.** The green "Pushed" card came first and Add another zip was the glowing button. Now the failure comes first, "Pushed" isn't green, the bar at the bottom says the build failed, and the last step stays red after Keep it. The same goes for a release that isn't finished.
- **No notification when checks failed.** Only a pass sent one, so you could wait in another window for nothing. A failed check, a possible secret, or anything else in the way of the push now sends one too.
- A stray character (a "6", or another, depending on the fonts) after "Everything going on", in the bug report's hidden words, and on the review page.

### Changed
- **Green means ready.** Running is blue, done is a tick, and a selected project's state keeps its own colour ("Checks failed" was green there).
- GitHub's jobs say Passed, Running, Waiting, Failed, Skipped or Cancelled, not only by the colour of a light. So do the checks here, and screen readers.
- When a build failed because of GitHub itself (a download or network error), Re-run on GitHub is the main button.

## [0.6.0-beta.21] - 2026-12-28

### Fixed
- **Self-test:**
  - One that ran over midnight failed at History ("3 pushes today").
  - Its folder stayed in the cache for good if StowLock was closed while it ran. One like that is now removed by the next self-test, once it's a day old.
  - It put a made-up token in StowLock's own environment for a moment, which isn't safe while the app is doing other work. It now only looks at what a project's code would be given.
  - The fix prompt for a failed Tests check named a file that no longer exists. A test now makes sure every file named there does.

### Added
- The self-test checks what's suggested after a release candidate.

### Under the hood
- The self-test was one function of about 910 lines. It's now a table of its 23 checks and a function for each (`src/selftest/checks.rs`). Before the fixes above, the old and new versions gave the same results.
- That was the last of the five long functions: the roadmap is empty.

## [0.6.0-beta.20] - 2026-12-28

### Fixed
- **A release that GitHub didn't create was called "Done".** The tag was there but the release wasn't, and once GitHub's build ended the project left the list a minute later, along with its Finish the release button. It now says "Release not finished" and stays until you finish it or remove the tag.
- **Deleting an old release from History changed the project on Stage.** Its version was forgotten, and so was a release of its own that still had to be finished. Now only the release you deleted changes.
- After you delete a release whose build failed, its card no longer offers to delete it again.
- GitHub's build card: a job with one step says "1 step" (it said "1 steps"), a new build "Started just now" (it said "0 min ago"), and a build with no release has Close this, not Keep it.

### Under the hood
- The cards after a push were one function of about 330 lines. Each now has its own (building, passed, failed, cancelled, no longer followed, release not finished). Before the fixes above, the old and new versions drew the same 19 cards and did the same for 63 button presses.
- The screenshot test draws these cards too.

## [0.6.0-beta.19] - 2026-12-28

### Fixed
- **The built-in checks left out some of a project's own code.** They run in a copy of the project, and that copy never had its top `bin`, `build`, `deps` or `vendor` folder, whatever the language. So a Dart app's code in `bin/` wasn't checked, a shell project with its scripts in `bin/` was skipped, a C project that builds with its `vendor/` folder could fail, and a website's links into `build/` were called broken. Now only the folders that language's own tools make are left out. This is for projects without a GitHub workflow StowLock can run, in languages other than Rust, Node, Python and Go.

### Under the hood
- The code that decides each language's checks was one function of about 440 lines. It's now `src/langs/plan.rs`, with a function for each language and build tool. It picks the same checks as before (1,620 old and new plans compared).

## [0.6.0-beta.18] - 2026-12-28

### Fixed
- **A push with nothing new in it** sent the notification "Pushed to GitHub: StowLock is watching GitHub's build". It now says "Nothing to push": GitHub already has those files, and there's no build to watch.
- A step that needs two missing tools reads "which aren't installed here" (it said "isn't").

### Under the hood
- The code that deals with finished background work was one 556-line function (`src/app/handle.rs`). Each kind of result now has a function of its own, grouped by setup, projects, GitHub, and updates. The code was moved, not rewritten.

## [0.6.0-beta.17] - 2026-12-28

### Changed
- **A new repo's description starts empty.** StowLock filled in "…, a vibe-coded project", which showed on the repo's GitHub page and in the starter README. Now it's yours to write, or leave out. Repos already on GitHub keep what they have.

### Under the hood
- The code that runs a project's GitHub steps was one 517-line function. It's now `src/preflight/plan.rs`, with a function for each part: starting a job, preparing a step, a step that can't run here, a step that failed, and the summary. Nothing it does or says has changed (the old and new versions gave the same results on 80 test runs).

## [0.6.0-beta.16] - 2026-12-28

### Added
- **Release candidates.** After `v1.0.0-rc.1` StowLock suggests `v1.0.0-rc.2` (it suggested `v1.0.0-beta.1`, a step back), then `v1.0.0`. With a beta open it offers a Release candidate, and a project still on 0.x is offered its First full release. They're marked RC, not BETA, on Stage, Projects, the review and bug reports. They're pushed as pre-releases, as before.

### Fixed
- **Next version numbers.** A project with only betas was offered `v0.0.1-beta.1` and `v0.1.0-beta.1`, and "Next fix" could be older than the open beta. Every version offered now counts as newer than everything released.
- **The latest tag** could be `v0.2.0-beta.3` after `v0.2.0` was out (git's sorting). Tags are now put in version order.
- The review page said a new project's first release goes to "Everyone using an older version", and that its notes list commits "since the last release".
- After Replace (a newer zip of a project in the list), the log goes on with a new run straight away, and says which zip was loaded.
- Counts: "1 files" can't happen any more, and thousands are marked. Dates in other years have their comma, and 9.96 s reads "10 s", not "10.0 s".

### Changed
- Fields on Stage and in Settings start at the same place on every line, icon-only buttons have their icon in the middle, and words beside a card's heading sit at its right edge.
- Said once: the ready screen no longer repeats the version, the secret scan and "Ready to push" in three places; the Next card (the bottom bar said the same) is gone; Projects names its folder once; changes read "1 added, 2 changed" instead of "+1 ~2 −0"; and the review gives the number of tests instead of the commands.
- Bug report: Copy report is the one main button. "Keep a copy" is gone (Save to file does it).
- The main button's glow is still. Moving, it redrew the window for as long as it was on screen.

## [0.6.0-beta.15] - 2026-12-24

### Fixed
- **A bug report could name another project's failing command.** The logbook kept one "failing command" for every project, so with two zips loaded, a check failing in one showed as the Failing command (and in the AI prompt) of the other, even when its own checks had passed. Each project now keeps its own, and a new run clears only its own.

## [0.6.0-beta.14] - 2026-12-23

### Security
- **zip 2.6.1 → 9.10.1**, which clears GitHub's three Dependabot alerts for StowLock (zip cloaking, unbounded symlink targets, AES HMAC on early end of file). StowLock was unlikely to be affected: it unpacks zips itself rather than with zip's `extract()`, skips symlinks, never uses encryption, and refuses any path outside the folder. An entry whose name can't be read is now skipped as unsafe too.

## [0.6.0-beta.13] - 2026-12-23

### Fixed
- **A step stopped at its workflow's own `timeout-minutes` was called StowLock's limit.** It said nothing had failed and it would most likely pass on GitHub, and Allow more time changed a setting that didn't apply, so re-checking stopped at the same place. GitHub stops the step at that limit too, so it's now shown as a failure ("ran past its workflow's N min limit"), with what to do: raise `timeout-minutes` or make the step quicker.
- **Container jobs ignored the workflow's time limit** and always got at least an hour, while a time-out was reported with the wrong limit. They now keep the job's `timeout-minutes`, or an hour at least without one, and report the limit they had.
- Time-out messages pointed to Settings › Checks › Test time limit; it's under Settings › Checks › Advanced.
- The window tests ran the real `rustup check`, so on a computer whose Rust was behind, the "Update Rust" notice's Later button was clicked instead of the ready pop-up's and a test failed. The tests no longer depend on this computer's Rust or the network.

## [0.6.0-beta.12] - 2026-12-18

### Fixed
- **A check stopped at StowLock's time limit was reported as the project failing.** A step that took more than 5 minutes was stopped and shown as "timed out", with a fix prompt asking your AI to fix the project and listing lines that had passed. Now:
  - The default time limit for a step is 30 minutes (GitHub allows six hours). Upgrading moves the old 5-minute default to 30 once; a limit you chose stays.
  - A workflow's own `timeout-minutes` (on the step, or its job) is kept here, as on GitHub, instead of StowLock's setting.
  - A step stopped at the limit says so ("ran past StowLock's 30 min limit", nothing had failed), with **Allow twice as long and re-check** (up to six hours) and Push anyway; there's no fix prompt, here or in a bug report, since there's nothing to fix.
  - The limit can be set up to six hours (Settings › Checks › Advanced › Test time limit).

## [0.6.0-beta.11] - 2026-12-13

### Fixed
- **Matrix jobs showed as "${{ matrix.name }}".** A job with a matrix is one job per matrix entry on GitHub, each with its own name (and often its own container image). StowLock now reads the matrix (its lists, `include` and `exclude`) and fills the values in: "Debian 13", "Fedora" and so on. Container matrix jobs become one job per image, so Run it here runs each in its own image. A matrix job that runs on this computer is checked once here (its first entry), with the others listed as running only on GitHub: the same steps twice on the same computer would only double the wait.
- **A GitHub build where several jobs failed was shown under the first one's name**, with lines from all of them run together (the same block could show twice). Every failed job is now named ("Debian 13 (…), and 1 other job"), and each one's last lines are under its own heading, here and in the fix prompt.
- **Health's tiles were uneven**: one wide, the next squeezed and cut off. They're equal now.
- **Find anything**: the chosen command is highlighted across its whole row, and the shortcuts line up in a column.

### Added
- **GitHub's vulnerability notice on a push** ("GitHub found 6 vulnerabilities … (2 critical, 2 high, 2 moderate)") was only in the log. It now shows on the pushed card, with See the alerts, and in a bug report's warnings.

## [0.6.0-beta.10] - 2026-12-12

From a review of the code; most of what it raised was already handled (see below).

### Fixed
- **A link or folder that couldn't be opened did nothing.** If xdg-open is missing, a notification now says StowLock couldn't open it and how to fix that, instead of the click doing nothing.

### Changed
- The README's install section says how the installer checks what it downloads (the release's SHA256SUMS, and its minisign signature when minisign is installed), and how to read the installer before running it.

### For developers
- The widths that decide when Settings shows its list of sections are named (SIDEBAR_WIDTH, SETTINGS_LIST_ROOM), with why.
- `tools::install`'s comment was above the wrong function; it's back with it, and says why a package name can't run anything (checked, and passed to pacman as separate arguments, with no shell).

## [0.6.0-beta.9] - 2026-12-12

### Fixed
- **A pinned shellcheck was replaced by this computer's.** When a workflow step downloads a set version of shellcheck (from its releases, say) alongside `cargo install` tools, StowLock built the cargo tools in its own tools folder but dropped the shellcheck download, so the checks found the system's shellcheck instead. Arch moved to 0.12.0, and a project that insists on its pinned 0.11.0 failed here though it passes on GitHub. Now StowLock installs that same version in its own Python environment, from shellcheck-py (which carries the real shellcheck), ahead of the system's for that job. The version is read from the step itself, a variable it uses (in the workflow or a file it sources, like scripts/tool-versions), or the step's name.

## [0.6.0-beta.8] - 2026-12-09

Less outside the app, tidier inside it.

### Added
- **Automatic, for how many projects are checked at once** (Settings › Checks › Advanced): one to four, from the computer's cores and free memory (a check can keep four cores busy and take 3 GB). One and Two are still there.

### Changed
- **Fewer outside programs.**
  - Desktop notifications go straight to the desktop's notification service over D-Bus, instead of through the notify-send program (using the D-Bus library the window already had: nothing new to install).
  - File pickers are the desktop's own, through the desktop portal, without trying KDE's and GNOME's dialog programs first.
  - Downloaded tools (actionlint) are unpacked in Rust, without the tar program.
- **The project's scripts are Rust.** The checks, release signing and the AUR files are `cargo xtask check`, `cargo xtask sign` and `cargo xtask pkgbuild` (xtask/). `scripts/check.sh` and `scripts/sign.sh` stay, as one-line wrappers, so the workflows and `sh scripts/check.sh` work as before. The signing key is still only read from the environment, kept in a private file while signing and deleted, and never printed. The release workflow checks the key secret just after installing Rust, before anything is built.
- The AUR package lists xdg-desktop-portal for file pickers; kdialog and zenity are now only for the questions asked when the window can't open.
- Full link-time optimisation for the release build: a smaller app, for a slower build.

### Fixed
- **A bug report made while checks ran said "Running, 0 ms".** It now says how long so far ("1 min 30 s so far") and which step is running.

### For developers
- `src/preflight.rs` (3,500 lines) is a folder, by job: the check environment, GitHub's fonts, reading results, missing tools, the workflow runner and the language checks. `src/app/stage.rs` (2,400 lines) is a folder with a file per kind of card. Nothing behaves differently.
- GitHub build states have `finished()` and `worth_following()`, in place of the same list of states in several places.
- The window tests share one setup helper instead of the same lines eleven times.
- serde_yaml (archived) is replaced with yaml_serde, the YAML organization's maintained fork, with the same API.

## [0.6.0-beta.7] - 2026-12-08

Countdowns you can trust more, and a tidy push pop-up.

### Fixed
- **Countdowns ran out too soon.**
  - While checking: each job's countdown came from its last passing run alone, so one quick run (after a small change) made the next countdown short. Now StowLock keeps each job's last five passing times and counts down from the second longest: it would rather finish early than run out while a job is still going.
  - Runs that shared the computer with another project's check aren't learned from (both were slower than usual).
  - GitHub's build: its usual length came from runs' "created" to "last updated" times. Now it's from when each run started (not queued), first attempts only (a re-run's "updated" time is when it was re-run), and from the same kind of push: a version tag's runs, which can include publishing, are timed by earlier tag runs, not quick branch pushes. Also leaning long.
  - A re-run on GitHub starts its own clock, instead of counting from the first attempt (it showed as overdue straight away).
- **The push pop-up wasn't lined up.** Every pop-up was 2 px too short for what's in it, so a scroll bar appeared, and the contents didn't leave room for it: cards and buttons ran under it, past the close button's edge. The "Don't show this" switch is now on the buttons' line.

## [0.6.0-beta.6] - 2026-12-08

Everything fits its window, from the smallest size it allows, and checks wait for you again.

### Changed
- **Checks wait for Stage & check again.** Starting the checks as soon as a zip is added is off by default, so you can change the name, version or details first. It was on by default since beta.2, so upgrading turns it off once; turn it back on in Settings › Checks › "Start the checks when a zip is added".

### Fixed
- **Pages were cut off on the right in smaller windows.** At the window's smallest size (760 px), the Settings page and the Stage page were wider than the window: Settings' switches and fields were out of sight. Now:
  - Settings' section links go onto as many lines as they need.
  - A row of buttons goes on to another line when it doesn't fit, everywhere (Copy for AI, Copy fix prompt for AI, Run, Push, Help, Report).
  - The steps along the top (Zip, Where it goes, Check, Review, GitHub build) show only the current step's name when there's no room for all of them; the others keep theirs as a tip.
  - The repo name field can be narrower, so the Repo name line fits.
  - The Settings list down the left is shown by the window's width alone: a page pushed wide used to bring it in where there was no room.
- **A long GitHub name pushed the sidebar's account line out of the sidebar.** It's shortened there with "…"; the tip has it in full.
- **A package server refusing a download looked like a broken project.** "429 Too Many Requests" or a 502 from a package server (Maven Central does this to GitHub's shared machines) now says so in the result: not your code, try again in a few minutes. The Languages workflow tries such a sample once more after a minute.

### For developers
- A test opens every page and pop-up at four window sizes (760×540 to 1600×1000) and fails when anything needs more width than it gets; the window reports it itself while testing (`Fit.check`, ui/theme.slint).

## [0.6.0-beta.5] - 2026-12-08

### Added
- **Run it here, for jobs GitHub runs in a container.** When a check leaves a job to GitHub because it runs in a container there (an Arch image, say), the review page and the stage page say so, with a **Run it here** button; the "checks passed" pop-up has **Run it here first**. One click turns on Settings › Checks › Container jobs, installs podman if it's missing (after your password prompt) and checks just those jobs here, in the same image as GitHub: problems that show only there, like text that's wider with that image's fonts, turn up before you push. Podman stays optional.

### Fixed
- The note on a container job said "Settings › Checks › Containers"; the setting is called **Container jobs**.

## [0.6.0-beta.4] - 2026-12-08

### Fixed
- **A cancelled GitHub build said "Still building", or "passed".** A run cancelled on GitHub ends as "completed, cancelled": StowLock only knew failures, so it took a cancelled run for a passed one. It now says "GitHub's build was cancelled", with View the build and Check again.
- **StowLock could stop following a build and keep saying "Still building".** It gave up after 40 minutes, or after 5 minutes of GitHub errors (an HTTP 502, say), without telling the window. Now a GitHub hiccup only makes it ask less often (up to every 5 minutes), it follows a build as long as GitHub lets one run (six hours, plus queueing), and if it does stop, the card says so ("No longer following GitHub's build", with why) and offers Check again.
- **Checks sorted and told time like this computer, not like GitHub.** Tests ran with your language settings and time zone. GitHub's machines use plain C.UTF-8 and UTC, so a test that lists files in order (expecting "\_\_init\_\_.py" before "engine.py", as on GitHub) failed here. With "clean home" on, checks now get LANG=C.UTF-8 and TZ=UTC, and none of the LC_ settings; a workflow's own env: still wins.

## [0.6.0-beta.3] - 2026-12-06

### Fixed
- **Gradle's reason for failing is in the report.** When a Gradle build failed, the fix prompt and the failure output showed "Build failed with an exception" but not what went wrong. Gradle puts the reason under "* What went wrong:" (and the place under "* Where:"), in lines that rarely say "error": those sections are kept now, here and in GitHub build failures.
- **The Kotlin sample builds with Gradle 9** (the Languages workflow's kotlin-gradle job). GitHub's Ubuntu machines moved to Gradle 9, which the sample's Kotlin 2.0.21 doesn't support; it uses Kotlin 2.3.21 now (Gradle 7.6.3 to 9), and declares the JUnit Platform launcher, which Gradle 9 no longer adds by itself.

## [0.6.0-beta.2] - 2026-12-06

Buttons work on the first click, the window holds still while checks run, and a zip starts its checks by itself.

### Fixed
- **Buttons needed two clicks.** Every button has an invisible layer for keyboard focus, and the first press went to that layer (to select the button) instead of the button, so only the second click did anything. The first click works now; Tab still moves between buttons.
- **A click could be lost while something updated beside it.** Lines on screen are now matched by what they are rather than where they sit, so a spinner or a new line next to a button no longer rebuilds the button halfway through your click (or takes its keyboard focus).
- **The window moved while checks ran.** Explanations whose words change mid-run (the time left, GitHub's build estimate) keep the same height. "Waiting for GitHub to start" holds the place of the first job, and the build estimate is worded to fit. The open log keeps one size and follows its newest line, staying where you are if you've scrolled up to read.

### Changed
- **Checks start when a zip is added**, with no Stage & check click. StowLock waits for your GitHub repo list first, so it knows whether this is a new repo or an update. Anything that needs a decision (a name that won't work, a folder in the way) still waits for you. Nothing goes to GitHub until you push. Turn it off in Settings › Checks › "Start the checks when a zip is added".

## [0.6.0-beta.1] - 2026-12-06

A new look, drawn a new way: StowLock is all Rust now, with its window made in Slint instead of egui, and cards, buttons, status lights and pictures rendered in Blender. Everything the app did before, it still does; this beta is for finding anything the move missed.

### Changed
- **The window is drawn with Slint.** The screens are the same (Stage, Projects, History, Health, Settings, the bug report), with the same buttons in the same places and the same keyboard shortcuts. Underneath, each screen now says what it shows as rows of cards, settings and buttons, and the window draws them. egui is gone entirely.
- **Rendered materials.** Cards and buttons have a soft 3D edge and shadow, the project list has glass status lights, the Ready card has an emerald seal, and the empty Stage shows the StowLock lock on a pedestal with a zip parcel beside it. Each is rendered at twice its size, so it's sharp on HiDPI screens, in light and dark versions made from the theme's own colours. They're made by `assets/blender/render.py`, which builds every scene in code (Blender's Python module, bpy 5.3), so a colour change is one edit and a re-run.
- **Plain look** (Settings › Appearance) now means flat colours instead of the rendered materials.
- **Long text scrolls in its own box** (a check's output, the bug report preview, the log), so the buttons under it stay in reach.
- **The tour** sits in the corner, so the part of the window it's describing stays visible.
- The quick self-test (`--self-test --quick`) now draws the whole window once in memory, so it checks the interface, its fonts and pictures can be shown.

### For packagers
- StowLock now links fontconfig and FreeType (installed on every desktop). Building needs their development files; the AUR package depends on `fontconfig` and `freetype2`.
- The click-through tests use Slint's testing backend: they click through the real window, without a screen, as a screen reader would.
- The release signing works with minisign 2 (released December 4, 2026), which makes post-quantum keys by default: StowLock's signatures stay Ed25519 (`-E`), so every installed StowLock can still check its updates. The signing dry run now says why it failed, and cleans up after itself.

## [0.5.0-beta.1] - 2026-12-06

The first 0.5 beta: built-in checks for every common language, ready for the weeks of testing.

### Added
- **Built-in checks for many more languages.** Java and Kotlin (Maven or Gradle, using the project's wrapper when it has one), C and C++ (CMake with CTest, Meson, or make and its test target), C#/.NET, Ruby, PHP, Swift, Dart and Flutter, Elixir, Deno and Bun, plain websites and shell scripts. A project without a GitHub workflow of its own now gets its language's usual build and tests before the push, with the test count on the Ready card. Projects with a workflow run that, as before.
- **Recognised from their files**, with a matching `.gitignore`, a run command and a starter README for each.
- **Builds happen in a copy** of the project, so build folders never end up in a push, and downloaded packages (Maven, Gradle, NuGet, gems, Composer, pub, Hex, Deno and Bun) are kept in StowLock's cache between runs.
- **Websites:** every link between the site's own pages, styles, scripts and pictures is followed, and each script is checked to parse.
- **Health lists the tools your projects need**, only for the languages you actually have, with Install (or the command to copy, for Swift, Flutter and Bun, which come from the AUR). A missing tool skips that check with how to install it; it doesn't fail.
- **`stowlock --check <folder>`** runs a project's checks from a terminal and prints the result (exit 0 passed, 1 failed, 3 skipped), for trying a project without loading a zip.
- **A Languages check on GitHub** runs StowLock's checks on a sample project per language, with each language's real tools, on every release tag.

### Fixed
- Tools installed in your home folder (Bun, Deno, .NET, an npm folder) can now be run by sandboxed checks; the rest of your home folder stays hidden.
- A check that fails because packages couldn't be downloaded says so ("couldn't reach the internet"), so it isn't taken for a problem in the code.
- In bug reports, a "[lines left out]" note now carries the time of the lines it stands for, so "Latest log lines" stays in time order.

## [0.4.0] - 2026-12-05

The first full release since 0.2: everything from the 0.4.0 betas, tried on real projects over two weeks (beta.13 with only the version changed).

### Highlights
- **Several projects at once.** Load as many zips as you like: each is unpacked and checked in turn, the list on the left shows where each one stands, and finished ones leave the list after a minute (they're in History).
- **Ready to push, in one place.** Once the checks pass, a card at the top of Stage says so with the push button right there (Ctrl+Enter too). Projects you're not looking at are listed in one pop-up that pushes them all, then closes itself.
- **Checks that behave like GitHub.** The project's own workflow runs here, job by job, in a sandbox with a clean home folder and GitHub's fonts. Steps that only make sense on GitHub's machine are said so; a container job can run here with podman. Tools a project needs (shellcheck, cargo-audit, cargo-deny, actionlint) are fetched into StowLock's own folder, no password needed.
- **A countdown for everything.** The checks count down from last time, on a ring; GitHub's build counts down from the project's recent builds, and says when a build runs longer than usual.
- **Failures that explain themselves.** A failed check names the failing test, blocks the push and writes a fix prompt for your AI. A failed GitHub build says where it failed and quotes the error, with Re-run and Copy for AI first and taking the release down set apart.
- **A cleaner layout.** Finished sections fold to one line, text is easier to read, plain words throughout ("Where it goes"), and Settings › Checks has three recommended switches with the rest under Advanced.
- **Times as you'd say them.** 12-hour clock with a 24-hour switch, and lengths like "1 min 43 s".
- **Bug reports you can trust.** Each project's runs are kept under its own name, failed GitHub builds are described, test counts add up, and Health says how the last close went (a restart or logout counts as a normal close).

The betas' full notes follow.

## [0.4.0-beta.13] - 2026-12-02

The release candidate again: actionlint without installing it, a clean close on restart, and smaller fixes from using beta.12.

### Added
- **StowLock fetches actionlint itself.** A project whose workflows or scripts use actionlint (the GitHub Actions workflow checker) no longer has its checks skipped when actionlint isn't installed: StowLock downloads version 1.7.12 from actionlint's GitHub releases into its own tools folder, checks it against the release's published checksums, and uses it. Nothing system-wide, no password. Clear caches removes it with the other tools. Offline, the step says it can't run here, as before.

### Fixed
- **A restart, shutdown or logout counts as a normal close.** StowLock now hears the system's "please quit" and closes as if you'd closed the window: settings saved, a clean exit recorded, and the log says so (and what was cut off, if a push or check was running). Restarting with StowLock open used to flag it as an unexpected close.
- **Health no longer blames Settings for an unexpected close.** "Settings & state" only flags settings that can't be read or saved. How the last run ended has its own line, **Last close**: working after a clean close, "needs attention" after a crash or power loss, with where to find its report.
- **The pop-up closes when everything in it is blocked**, rather than staying open with nothing to push; each project's row in the list says why. Ctrl+K › Push all says so too.
- **The countdown counts setting up toward the first job** (making a Python environment before its first step, say), so it no longer reads a little low at the start.

### Tidied
- **The Ready card says the headline:** "3 jobs passed · 3,436 tests · no secrets · 6 min 43 s". The full summary is in the folded Checks row.
- A step that can't run here reads "1 step needs `actionlint`, which isn't installed here · GitHub runs it", and the check card no longer repeats "Can't run here:" beside a badge that says it.

## [0.4.0-beta.12] - 2026-12-01

The release candidate again, with the layout cleaned up after a UX review: less on screen at once, clearer text, and one obvious place to push from.

### Changed
- **Ready to push, at the top of Stage.** Once the checks pass, a card at the top says so (what passed, how long it took, no secrets) with **Push vX to GitHub** and **Review files first** right there, and Ctrl+Enter pushes. Pushing shows the pop-up with the push going through, which then closes itself.
- **One place to push from.** With the checks passed, the bottom bar only shows where things stand; its push button is gone. (It still appears for pushing past a check, which goes through the review.) The Push all page is folded into the ready pop-up: Ctrl+K › Push all ready projects opens it with every ready project, and blocked ones listed with the reason.
- **Finished sections fold up.** After the checks pass, Unpacked, Checks and Try it first each shrink to one line with a short summary. Click one to open it. A section that needs you (a large file, a failed check) stays open.
- **The checks count down on a ring.** While the checks run, a ring at the top of the checks card shows the time left (from last time) with what's happening beside it. The first check of a project shows the time so far and says it's timing the run. The running job's row says "Running" with its own time instead of the moving bar.
- **A failed GitHub build puts the fix first.** **Copy fix prompt for AI** is the main button, then Re-run on GitHub and the build log. **Delete release and tag…** is set apart below a line, with what it's for.
- **Simpler Settings › Checks.** Three recommended switches in plain words (run the tests, behave like GitHub's machine, block possible secrets), a line saying when you're on the recommended settings or a button to go back to them, and everything else folded under **Advanced**.
- **Plainer words.** "Route" is now **Where it goes**. A "?" explains sandbox, clean home and GitHub's fonts on the checks card, and Archive only; a container job's row says how to run it here.
- **Easier-to-read text.** Secondary text is lighter in the dark theme and darker in the light one (at least 6.7:1 contrast everywhere, up from 5:1), and small text is a little bigger.
- **One rule for notices** (docs/notices.md): the page says where things stand; a pop-up only for projects you're not looking at; a toast for a quick "done", and it waits while a pop-up is open; a desktop notification only when StowLock isn't in front. So the project on screen gets the Ready card, not a pop-up as well.

## [0.4.0-beta.11] - 2026-12-01

The release candidate again: the checks count down, and test progress reads cleanly.

### Changed
- **The checks count down.** After a project's checks pass, StowLock keeps how long each job took. Next time, the bar at the bottom reads "Checking · about 4:20 left", the project in the list shows "Checking · 4:20 left", and the running job's row counts down too. A project's first check still counts up, since there's nothing to go by yet. A check that runs past last time's length says "taking longer than last time" rather than sitting at 0:00, and for Python projects it uses pytest's "[ 45%]" to guess what's left.
- **Test progress reads cleanly while the checks run.** A long row of pytest's dots used to run off the edge and end in "…", which looked like dots piled on top of each other, and the "[ 45%]" at the end was cut off. Now the row of dots is shortened to fit, keeping the newest ones (so an F for a failed test stays visible), and the line always ends with its percentage.
- **Ctrl+K can re-check the project** on screen ("Re-check this project").

## [0.4.0-beta.10] - 2026-12-01

The release candidate again, with small fixes to what the check summary says. Nothing here changes whether a push is allowed.

### Fixed
- **The test count added up only the last result.** A job that runs pytest more than once (with and without an optional engine, then a small extra suite) showed only the last run's count: "6 passed" instead of "2263 passed, 11 skipped". Every pytest result in a job is now added up.

### Tidied
- The check card says "No secrets found", like the steps table, instead of "0 secrets found".
- The check card's summary no longer starts with "Passed:" (the badge above it already says so), and its time reads "1 min 43 s" instead of "103.2s".

## [0.4.0-beta.9] - 2026-11-30

The release candidate again: two fixes from a beta.8 report, and a better time estimate for GitHub's build.

### Fixed
- **A failed step could be shown as passed.** If a project's own output said something "is not installed" (for example a heading like "== Tests (the Rust engine is not installed)"), StowLock took that to mean a tool was missing on this computer, filed the step as "can't run here", and showed the job as passed. Now that only counts when it's what the step stopped on, near the end of its output, and never from a heading. A step that couldn't run here is never counted as passing: the jobs line says "test passed, 1 step couldn't run here", and the summary lists steps that couldn't run even when another one failed.
- **Checks that start their own PipeWire (or anything with a socket) failed with "Connection refused".** Each job's runtime folder sat deep inside the build cache, and a socket's path can't be longer than 108 bytes, so with a long project or user name the socket couldn't be made. The runtime folder now has a short path, like GitHub's: /tmp/stowlock-run/… in the sandbox, and a private /tmp/stowlock-run-<you>/… without it.

### Changed
- **GitHub build countdown when a build runs long.** Before, once a build passed this project's usual time, the countdown said "soon · any moment" until it finished, however long that took. Now it goes by the steps GitHub has finished, says "left, maybe", and explains that the build is taking longer than usual. "Any moment" only shows once every step is done.
- A workflow that starts a little after the others (often the release workflow on a tag) now counts toward the usual time too. Before, only the workflows seen first did.

## [0.4.0-beta.8] - 2026-11-30

The release candidate again: fixes from using beta.6 and beta.7, and times that read the way you'd say them.

### Fixed
- **With several projects loaded, each push is recorded under its own name.** Loading five zips at once could file one project's steps under another's run in bug reports, because they all shared the first empty run. Each project now gets its own run, and the last 3 runs of each project are kept (before, 3 in total).
- **A failed GitHub build says where and why in the log.** The log line now names the project, version and the step that failed ("GitHub's build failed: me/app v1.2.0 at Tests (Arch) (cargo test)"), followed by the key lines of that step's log. Bug reports have a new **GitHub build** section for the current project, which you can leave out like the others.

### Changed
- **12-hour clock.** Times on screen read "7:42 PM": Ready around, Last checked, when a zip was saved, History, saved reports, Health and About. Turn on **Settings › Appearance › 24-hour clock** for "19:42". Logs and bug reports keep 24-hour times with seconds, so they sort and can't be mixed up.
- **Lengths of time read naturally**: "1 min 43 s" and "1.8 s" instead of "102601 ms", in the log and in bug reports.
- **Commands in the log end with "exit 0"**, "timed out" or "stopped", instead of "exit Some(0)".
- **History groups pushes under "Today", "Yesterday" or "Monday, Nov 23"** instead of "2026-11-23", with the times lined up.

### Tidied
- The projects list on Stage and the Projects page show the last push as "today 7:59 PM" (it read "2026-11-30 19:59").
- GitHub's "##[error]" markers are left off the lines quoted from a failed build's log.
- "0 possible secret(s)" reads "No secrets found" (or "1 possible secret", "3 possible secrets").
- The check summary no longer says Passed twice, and reads "Ran 2 of 5 GitHub steps here · "Tests (Arch)" runs only on GitHub · 3 steps only for GitHub's machine · 213 tests passed".
- A project whose check script runs the same tests twice shows "213 tests passed (run twice)" instead of counting every test twice.

## [0.4.0-beta.7] - 2026-11-30

The release candidate again, with two changes from using beta.6.

### Changed
- **Push straight from the ready pop-up.** The pop-up is now the push step itself. You no longer close it and look for Push in the bottom-right corner.
  - It shows what the review page shows, in short: the repo, version, new repo or update, private or public, the checks and the files. Any blocker or extra tick (a public repo, an older version) is right there too. **Push to GitHub** pushes from the pop-up, with the same half-second wait and Ctrl+Enter.
  - With several projects ready, it lists them all with a tick box each and pushes them one after another (**Push N projects**). Each row shows how its push is going.
  - When everything has gone through, it says **Pushed**, with View on GitHub, and **"This window will close in 5…"** counting down before it closes. If a push didn't go through, it stays open to show why, with Close.
  - **Full review…** on each row still opens the review page, for changing the version or details first.
  - Closing the pop-up while it's pushing doesn't stop the pushes: Ctrl+K › Push all ready projects shows how they're going.
- **Finished projects leave the list by themselves.** About a minute after a project finishes (pushed, and GitHub's build passed or there was none to follow), it leaves the list on the left, whether or not it's the one on screen. Before, one on screen stayed forever.
  - On screen, a line says "Done. Leaving the list in 0:45", with **Keep it here** if you want it to stay.
  - When it leaves, a note says it's in History.
  - A failed GitHub build stays in the list, because it needs you.

### Tidied
- Once pushing starts, the rows' tick boxes are hidden (greyed out, they looked like empty squares).

## [0.4.0-beta.6] - 2026-11-29

The release candidate for 0.4.0: fixes only. If nothing serious turns up in a week of use, this becomes 0.4.0.

### Fixed
- **A blocked project was still called "Ready to push".** When the tag already existed, for example, the bottom bar said "Blocked", but the project's row in the list said "Ready to push", and the ready pop-up and the Overview counted it as ready. The list now says **Blocked** and why ("Blocked: tag v1.0.0 already exists"). Blocked projects aren't counted as ready, and on the Push all page they're listed with the reason and can't be ticked.
- **Opening Push all again during a push threw away the pushes still waiting.** That could happen from Ctrl+K, the Overview, or a ready pop-up when another project finished its checks mid-push. Now it shows the pushes in progress instead.
- **One Esc closes one thing.** Esc with Ctrl+K open on the Push all page or the review page closed Ctrl+K and also went back a page.
- **"Passed" was put in front of skipped checks.** A project StowLock has no tests for showed "Passed · Skipped: …". It now says **Skipped**, in grey, on the review page and the Push all page.
- **The ready pop-up's switch label ran under its buttons.** The buttons now have their own line, with the switch under them.
- **The GitHub build ring's green arc didn't sit on its grey track.** Both are now drawn through the same points, and the arc has round ends.
- **The update progress bar's percent spilled over the bar,** and the bar and the percent measured different things: the percent was the download, the bar was the whole update in four equal steps. Now one bar covers the whole update, with the download taking most of it, and one line under it gives the same percent, the size and the time left.
- **A full disk now says so.** "No space left on device" from git (or anything else) showed as "Something went wrong". It now says the disk is full and suggests clearing the check caches.
- **Fewer git calls while drawing.** The bottom bar, the review page and the release card asked git for the project's tags on every frame, about 15 times a second during a check. The answer is now kept for a few seconds and refreshed after a push.

### Clearer
- The bottom bar's clock says it's the **total** time ("Checking sleeper · 0:25 total"). Hovering over a job's own time says "How long this job has taken".
- The ready pop-up lists every project that's ready, including one you said Later to before, so "Review all (2)" shows two rows.
- On the Push all page:
  - Ticking "Push it as a public repo" (or "Push it anyway") ticks the row too, so one tick does it.
  - An update shows how many files changed instead of how many files the project has.
  - With one project, the page is called "Push a project".
- Tick boxes are clearly visible in both themes.
- Less empty space below About in Settings: only as much as About needs to reach the top.
- **Other languages:** a project StowLock has no built-in checks for says "Skipped: no built-in checks for this kind of project yet (coming in 0.5)", with a note that its GitHub workflow steps run as its checks if it has any.

### Coming in 0.5
Built-in checks for Java, Kotlin, C and C++, C#, Ruby, PHP, plain websites and shell scripts. See "Coming next" in the README.

## [0.4.0-beta.5] - 2026-11-29

### New
- **Push several projects at once.** When two or more projects are ready, the ready pop-up's main button is **Review all**. It opens one page with a row for each project and a tick box on each, then one **Push N projects** button (Ctrl+Enter does the same). The Overview has **Push all ready** too, and so does the command palette.
  - The pushes run one after another, and each row shows how its push went: waiting, pushing, pushed with a link, or the reason it didn't push. One that fails doesn't stop the rest.
  - The same rules as the single review page apply: a project with a blocker can't be ticked, and a new public repo or an older version starts unticked and needs its own tick. The button waits half a second after the page opens, so a double-click can't push.
  - Each row keeps a **Review** button for when you want to change one project first.
- **A new logo without the dark tile.** The lock fills the square, so it's easier to recognise in the taskbar, and the gap under the lid and the keyhole are see-through, so it sits on any panel colour. The window icon, the sidebar and the app-menu icon all use it.

### Fixed
- **In Settings, Privacy, Help and About couldn't be reached from the list.** The page couldn't scroll far enough to bring them to the top, so clicking them did nothing you could see. Now any section comes to the top, and the one you clicked stays highlighted until you scroll.
- The sidebar now shows when you're on Everything going on: the link is green like other links, and it's highlighted while you're there instead of Stage.

### Tidied
- Overview cards lead with the next step: **Stage & check** for a project not checked yet, **Review & push…** for one that's ready, **See what failed** for one that failed.
- "Add zips…" on the Overview is now **Add another zip…**, as everywhere else.
- In Settings, a setting with no line under its name sits level with its control (Theme beside its three-way switch).
- The Bug report's tick boxes sit closer together.
- The refresh button beside "Existing…" on the Route card matches the other buttons.
- Removed two screenshots nothing used (`settings-light.png`, `projects-light.png`).

## [0.4.0-beta.4] - 2026-11-29

A tidy-up of every screen, so StowLock looks like one app, plus a fix that stops a blocked push going ahead.

### Fixed
- **A blocked project could still be pushed from the review page.** If the tag already existed, for example, the bottom bar said "Blocked", but the ready pop-up still offered "Review & push…", and the review page's Push button (and Ctrl+Enter) went ahead anyway. The review page now shows the blocker and won't push, and a project with a blocker doesn't get the ready pop-up.
- "Last pushes" ran the version into the date. The date now goes under the version.
- The GitHub build card's heading put the version in capitals ("V0.2.0-BETA.1"). Versions keep their case in headings now.

### Settings
- **Laid out like a settings app.** In a wide window the sections are listed down the left and stay put while the page scrolls. The one you're reading is highlighted.
- **One setting per row.** Each row has a short name, one grey line saying what it does, and its switch, choice or box lined up on the right. "Like GitHub's clean machine: a fresh home folder, without your desktop session" is now **Clean home folder**, with the explanation underneath.
- **Checks are split into three groups:** Checks before pushing, Match GitHub, and Safety and space. Offline sits under Sandbox because it needs it.
- Number settings are proper boxes ("300 seconds", "30 days") instead of something that looked like a button.
- The text boxes are all the same width and line up.
- The GitHub account buttons no longer look faded. Rust has its own row instead of a stray pill in the middle of a sentence.
- Exact mode shows its install command with a Copy command button, and says it isn't needed for container jobs.
- About has an Install StowLock row whenever this copy isn't the installed one.

### The whole app
- **One heading style for cards** (small grey capitals) everywhere, Health and the Bug report included.
- **Four text sizes** across the app: title, heading, body and small.
- **Two button styles:** green for the main action, outlined for the rest, plus a compact outlined one for buttons inside a row or list. egui's own buttons now match them.
- **Red buttons for anything that deletes or clears:** Clear logs and reports, Clear push history, Clear all, Delete release and Uninstall.
- **Pop-ups that ask you something dim the screen behind them.** The ready pop-up no longer looks like one more card, and its "Review & push…" is the only one in view.
- Plain card edges everywhere: the corner brackets are gone. The card where work is happening gets a stronger green edge instead.
- Links are green everywhere.

### Stage
- **The "not installed yet" notice shows only on the empty Stage,** and dismissing it is remembered. Settings › About keeps the Install button.
- **One spinner.** While a check runs, only the checks card spins. The project's row and the bottom bar show a steady mark and the time.
- **The empty Stage says less:** the drop area, the Choose button and a "More ways to add a zip" link. The log drawer stays hidden until there's a project (Ctrl+L still opens it).
- **After staging, the route is one line** ("Goes to github.com/you/project · Edit") instead of a card. Before staging, the Route card no longer repeats the zip name and the NEW REPO / BETA badges from the header.
- The checks card says how checks run as a plain line ("Sandboxed · clean home · GitHub's fonts"), instead of three labels that looked like buttons.
- The Downloads offer is one slim row, and says "Downloads" (or where the folder really is) instead of a bare folder name.
- "Add another zip…" sits clear of the scroll bar.

### Review and after pushing
- The review page's checks line is short: "Passed · 2 jobs (test, lint)". Type is in plain words ("New repo · private") instead of labels that looked like buttons. The hint at the bottom fits on one line.
- **After pushing, there's one button for each thing:** View on GitHub and Add another zip… in the bottom bar, Open folder in the card, and a "Watch the build" link for GitHub's build. The build time shows in the project's row and in the ring, but no longer on Projects as well.

### Health, Bug report, Overview
- Health: an **Install** button beside each missing tool, and "Install all missing" when there's more than one.
- Bug report: **Save and Copy** are the main pair. Open a GitHub issue, Keep a copy and Open log folder are in a **More** menu. The hidden-details count is one line instead of a big number in its own block.
- Overview leaves out counts that are zero ("2 projects · 1 checking", not "… · 0 building on GitHub · 0 need you · 0 done").

## [0.4.0-beta.3] - 2026-11-28

Lighter on your computer, and fixes from a full check of every screen.

### Faster and lighter
- **An idle StowLock no longer redraws every second.** Zips handed over from Dolphin and new zips in your Downloads folder are now noticed by a small background helper that wakes the window only when it finds one. StowLock now uses almost no CPU when nothing is happening.
- **About a quarter of the drawing while checks run.** The spinning circles used to redraw the whole window every frame. They now move 15 times a second and share one timer. Toasts no longer redraw the window every frame while they show.
- **The dot pattern behind the screens is one picture repeated**, not about 1,600 separate circles drawn every frame (more on a 4K screen).
- **Less copying while drawing.** Check results, the file lists and the project list are shared instead of copied on every frame. The log drawer only redoes its lines when a new line arrives. The bug report preview is no longer copied on every frame.
- **Fewer disk reads while drawing.** The Projects screen reads its saved settings only when they change. Settings looks up act, Docker and podman every few seconds instead of every frame. The bug report counts hidden details and crash reports when it's rebuilt, not on every frame.
- Checking a Downloads zip no longer happens on the window's own thread, so a big zip or a slow drive can't make the window stutter.
- Patterns used to read test output, versions and reports are built once instead of every time they're used.

### Fixed
- **The "Ready to push" pop-up was sometimes lost.** A check's result arrives a moment before its job ends. If the window drew in that moment, the pop-up was dropped and never appeared. It now waits for the job to end.
- Before staging, Stage showed an old "PIPELINE" box with six steps. It repeated the step rail above it and could show another project's run when several were loaded. It's replaced by a short "Next" card.
- In a small window, the "not installed yet" banner's close button dropped onto a line of its own. It now stays in the corner.
- Zips handed over by another launch arrive together; before, only the last one was loaded.
- On the Bug report screen, "Open log folder" no longer looks like one of the main buttons.
- Settings says that Exact mode (act and Docker) and container jobs (podman) are separate, so you don't need both.

## [0.4.0-beta.2] - 2026-11-28

### Fixed
- **Dropping a zip on the window didn't work on Wayland desktops** (KDE on CachyOS, for one): the window library StowLock uses can't receive dropped files on Wayland yet. On a Wayland desktop the window now opens through XWayland, where dropping works. To switch back to native Wayland, go to Settings › Appearance; it's sharper with display scaling, but dropping won't work there. If text looks soft with scaling, KDE's "Legacy applications (X11): Apply scaling themselves" option fixes it.

### New
- **Paste a zip:** copy one or more zips in your file manager, then press Ctrl+V in StowLock. Each one gets its own row.
- **New zips in your Downloads folder are offered** at the top of the window, with Load and Not now. StowLock waits until a download has finished. Settings › Folders & defaults turns this off or picks another folder.
- Stage lists the ways to get a zip in: drop it, Choose a .zip, Ctrl+V, or Dolphin's right-click › Open With › StowLock.

## [0.4.0-beta.1] - 2026-11-28

Several projects at once, container jobs, and fixes from your reports.

### New: several projects at once
- **Load as many zips as you like.** Choose several at once, drop several on the window, or add them one after another. Each gets its own row under Stage in the sidebar, showing where it is: checking (with the time so far), waiting, ready to push, failed, GitHub's build with its time left, or done. Each status has its own shape, not just its own colour. Click a row to open that project.
- **Checks take turns.** One project is checked at a time by default (each runs at full speed); the others wait in line and start by themselves. Settings › Checks › "Projects checked at the same time" allows two.
- **Pushing and GitHub's builds never wait.** Push one project while another is checked; every pushed project gets its own countdown.
- **Everything going on:** a card for each project, with what needs you first. Open it from "See all" in the sidebar, Ctrl+K, or an empty Stage.
- **A "Ready to push" pop-up** when a project's checks pass, with Review & push and Later. When several are ready at once, one pop-up lists them all. While you're typing it's a small notice in the corner instead, so it never covers your work. A desktop notification has an Open button that shows the project. The pop-up can be turned off (Settings › Checks).
- The bottom bar and Cancel name the project they act on ("Cancel cachyplay"). A project waiting in line says what it's waiting for, and Cancel takes it out of the line.
- **A newer zip of a project already in the list** asks whether to replace the older one or keep both.
- **Remove from list** takes a project off the list (nothing is deleted). A finished project leaves the list by itself 10 minutes after you've seen it.
- **Closing StowLock while projects are checking or pushing asks first.** GitHub builds keep going and their countdowns come back the next time StowLock starts.
- **An update waits for running work:** "Restart when it's done", or "Restart now", which names what it would stop.
- Alt+Down and Alt+Up move between projects; Ctrl+K has "Switch to …" for each.
- The window title and the taskbar icon say what's going on ("StowLock: 1 checking, 1 building"), with a progress bar on the icon where the desktop supports it.
- Each project's log lines are its own: the log drawer shows the project on screen, with a switch for every project's. Bug reports cover the project on screen; the others can be added.
- Projects shows which of your projects are in the list right now, with Open on Stage.
- The self-test waits for checks that are running, rather than slowing them down.

### New: container jobs and tool installs
- **Jobs that GitHub runs in a container (an Arch job, say) can run here too**, in the same image, with podman (Settings › Checks; off by default). The image is downloaded once, the first time, with its progress shown. A failure names the step it stopped in.
- **Missing Python and Node tools install with one click** ("Install pytest for checks") into StowLock's own tools folder: no password, nothing system-wide. Then the checks run again.

### Fixed
- **`cargo audit` and `cargo deny` failed in the sandbox** with "attempted to take an exclusive lock on a read-only path". They can now keep their advisory databases. The programs in `~/.cargo/bin` and cargo's settings are still read-only, and a settings file a check creates is removed afterwards.
- **When the sandbox stops a step, StowLock says so.** It no longer says "Checks failed" with a Copy for AI prompt. It says the sandbox blocked it, not your project, offers to Re-check without the sandbox once, and leaves the AI prompt out of bug reports.
- Bug reports keep well-known public projects readable, such as the RustSec advisory database or GitHub's own actions. Your own account and repos are still hidden.
- **The self-test checks your sign-in whenever you're signed in** (read-only), so the "Include read-only GitHub checks" switch is gone. A skipped check no longer turns an area amber on Health. Skipped checks give their real reason, and bug reports list them.
- **After an update, the title-bar, app-menu and taskbar icons show the new logo.** StowLock rewrites its launcher entry and icon when they differ, and asks KDE to read them again.

### Changed
- **Update progress:** a bar with the percent and the time left while it downloads, then each step by name (checking the signature, trying the new version, installing).
- **Saved attempts clean themselves up.** A project's attempts are cleared once a newer version of it is pushed. StowLock keeps the newest 3 per project and clears any older than 30 days (Settings › Privacy; 0 keeps them). Folders go to the Trash; git stashes are dropped. There's a "Clear all" button, and the sidebar counts only attempts you haven't seen yet.
- History shows the last 90 days, with "Show older".
- A failing test was called "a font difference" when a passing test's name had "glyph" in it. Only what failed counts now.

## [0.3.0-beta.2] - 2026-11-27

Fixes for everything found by going through 0.3.0-beta.1 screen by screen.

### Fixed: checks and the sandbox
- **A project without workflows showed the sandbox's own long command** as its result, which ran off the review window. It shows the project's command again (`python3 -m pytest`), in the summary, the output and the log.
- **Files a check writes are no longer pushed.** A `Cargo.lock` from `cargo test`, `__pycache__`, or a reformatted file is put back when the checks end: what goes to GitHub is what was in the zip. The log lists what was put back.
- **The sandbox shows less of your home folder.**
  - A variable such as `KUBECONFIG` or `GNUPGHOME` no longer makes the file it points to readable. Only certificate files (`SSL_CERT_FILE` and the like) are.
  - `~/.cargo` and `~/.rustup` are read-only. Only the download caches inside them can be written, so a check can't replace a tool you run later.
    If a project pins a Rust version you don't have yet, install it once yourself (`rustup toolchain install <version>`): a check can no longer install it.
  - Removable drives (`/run/media`, `/media`, `/mnt`) are hidden.
- **The build cache link no longer shows as a new file** in projects whose `.gitignore` has `target/` or `/target/`.
- **A damaged, half-downloaded, missing or empty zip is named when you load it**, with what to do, instead of "Something went wrong" after staging.
- The secret scan finds `AWS_SECRET_ACCESS_KEY=…`.
- Re-checking one job: the other job keeps its result (and the summary says "not re-checked", not "couldn't run here").
- Stopping the checks says so. It no longer shows the advice for failed tests, and jobs read "Stopped".
- A failed format or lint step is headed "Checks failed", not "Tests failed".
- Possible secrets are listed above the advice, in their own red box.
- "Re-check this job only" and "Copy output" are always visible, not inside the folded output.
- An explanation (a font difference, say) is shown as text, not as a command with a Copy button.
- Job rows follow the workflow of the zip just loaded, show how long the running job has taken, and shorten long names.
- The version is read from names like `Slow App 1.2.0 beta.3 source.zip`.
- Accented letters become plain ones in repo names (`Mÿ Prøject` → `my-project`).

### Changed: Stage
- **Review is a page, not a pop-up.** It shows where the push goes, the version, the commit message, the checks, who gets it, **the files that changed** and **the release notes** (from the project's CHANGELOG). Back and the push button are in the bar at the bottom; Ctrl+Enter pushes, Esc goes back.
- **After a push, GitHub's build and its countdown are at the top**, not below everything else.
- **The side panel sits beside the work at the default window size** (it needed a wider window before), and long lines in it shorten instead of running off the edge.
- The steps along the top: Review is the current step once the checks pass; stopped and skipped checks have their own marks; a project with no workflows has no "GitHub build" step.
- The old six-box pipeline is gone from the Unpacked card.
- After a push the heading says PUSHED, and "Try it" and "Edit route" are hidden.
- A project with no version shows NO RELEASE instead of STABLE.
- "After" in the side panel is the release before this one, never this one.
- "Next fix" and "Next feature" are offered only when the project already has a release to count from.
- The bar at the bottom says why Stage & check can't be pressed, says "Checking" while checking, and has the only Cancel button.

### Changed: Settings, Health and the rest
- **Settings is separate cards** (Updates, Appearance, GitHub account, Folders & defaults, Checks, Privacy, Help, About) with switches. Every link in the row at the top goes to its own card. There is one "Check for updates" setting.
- **Health starts with the self-test** and its results. Starting it from Ctrl+K opens Health.
- Health says "1 area needs attention"; the self-test says "passed · failed · skipped".
- A failed Rust check is explained in plain words.
- A 403 from GitHub is no longer always called a rate limit.
- The bug report counts every hidden detail, and shows the form before the preview on narrow windows.
- Each screen opens at its top. Clicking the screen you're on goes back to the top.
- Setup and install reminders show on Stage only, and scroll with the page.
- Ctrl+K stays in one place; the shortcuts list shows every row; the tour sits in the corner at one size; Esc closes the uninstall window.
- The window can't be made smaller than 760 × 560, and text never wraps a letter per line.
- A mistyped command-line option is named instead of ignored, and starting without a desktop says so plainly.
- The build countdown asks GitHub for the project's past build times once per build, not every 15 seconds.
- README brought up to date.

## [0.3.0-beta.1] - 2026-11-27

The redesign: one flight path, one main button.

### Changed
- **Stage follows the flow along the top:** Zip → Route → Check → Review → GitHub build, each step marked done, current, failed or still to come.
  - With a zip loaded, the heading is the project itself: its name, version, NEW REPO or UPDATE, and BETA or STABLE, with the zip's size and when it was saved underneath.
  - Once staged, the route shrinks to a one-line summary ("Edit route and details" brings the full cards back).
  - The bar at the bottom always holds the next thing to do.
- **The checks card has one row per workflow job:** waiting, running (with the step it's on), passed, failed, can't run here, or on GitHub only. Chips show how the checks run (Sandboxed, Clean home, GitHub's fonts). A failure starts with a plain headline such as "1 test failed in the test job".
- **A side panel on wide windows** shows this release (version, the one before it, changes, secret scan), what to do when a check fails, and the project's last pushes. On narrow windows it moves under the main cards.
- **A welcome screen with nothing loaded:** a large place to drop a zip, and your projects, newest first, to open again.
- **The sidebar has four places** (Stage, Projects, History, Health). Find anything (Ctrl+K), Settings and your account sit at the bottom.
- **Help and bug reports moved into Settings.** The Help menu is gone. Settings has a Help card (find a command, keyboard shortcuts, the tour, write a bug report, what's new) and a row of its sections to jump to.
- **StowLock opens at 1120 × 800** instead of 680 × 840, so the side panel fits. Small windows still work, with the sidebar as icons.
- New README screenshots.

### Added
- **A countdown for GitHub's build.** After a push, the build card shows:
  - a ring with roughly how long is left, and when it should be ready,
  - one row per GitHub job, with the step it's on ("Step 5 of 9 · cargo test").

  The estimate comes from how long the project's recent successful builds took; it's labelled as a guess, since GitHub sometimes queues a build first. With no earlier build to go by, it shows how far through the steps it is. The countdown also shows on Projects in the sidebar and at the top of the Projects screen, so you can stage something else meanwhile.

## [0.2.0-beta.7] - 2026-11-27

The last House Standard items.

### Changed
- **The bug report's main buttons are Save to file, Copy report and Open log folder,** as in the House Standard. "Keep a copy" and "Open on GitHub…" come after them.
- **Opening a GitHub issue:**
  - It warns "This creates a PUBLIC issue" (or, for a private repo, that only the owner can see it).
  - GitHub's form is filled in with the summary and system details only, never the logs.
  - The full report is saved as a file, and its folder opens so you can drag the file into the issue.
- **The icon's lock is all emerald:** a deeper emerald body under the lighter lid, so the whole symbol is StowLock's accent (it used to have a sky-blue body, close to Sluice's colour). It still reads at 16 px.

### Added
- **Bug reports say how checks ran,** for example "Checks: sandboxed · clean home · GitHub's fonts".

## [0.2.0-beta.6] - 2026-11-27

Checks that behave like GitHub's machine, and quicker fixing when they fail.

### Added
- **Sandboxed checks (bubblewrap).** With "Like GitHub's clean machine" on, a project's scripts and tests run in a sealed-off view of your computer. They see only:
  - the project,
  - StowLock's build folders and the tool caches (Rust, pip, npm, Go),
  - a fresh home folder,
  - the system's programs (read-only).

  They can't see your home folder, your keys, your running apps or your desktop. Files your own environment points tools at, such as a certificate bundle in `SSL_CERT_FILE`, stay readable. Your crates.io login stays hidden. Stopping a check stops everything inside it. If a step is stopped for writing outside the project, the checks card says so. On by default when bubblewrap is installed (Settings → Checks); otherwise the previous clean-machine method is used, and Your tools offers to install bubblewrap.
- **Offline checks** (optional, Settings → Checks): no network during checks, to find steps that quietly download things.
- **Re-check only the failed job.** When one of several jobs fails, "Re-check "job" only" runs just that job again, which is much quicker while you fix it. Before pushing, StowLock asks for one full check ("Run the full check").
- **Live output while checks run:** the newest lines of the running step, so a slow or stuck step is easy to spot.
- **What GitHub's log says:** when GitHub's build fails after a push, the build card shows the lines that matter from GitHub's log, with your details hidden. No need to open the log.
- **The House Standard extras:** Space Grotesk for the large screen titles (body text stays Inter), and a faint dot pattern behind empty areas. Settings → Appearance → Plain look turns the pattern off.

### Fixed
- **The tour is no longer interrupted** on a new install by StowLock switching to the GitHub account panel. That now happens when the tour ends.
- **A zip opened with StowLock stays on screen** on first run, instead of the account panel covering it.
- **"Settings & state" in Health is cleared on a clean start,** instead of staying "Broken" from an old notice until a setting was saved.

### Changed
- New screenshots in the README.

## [0.2.0-beta.5] - 2026-11-27

### Fixed
- **Check scripts find the build in `./target`.** StowLock builds in its own cache folder so builds stay quick and the project folder stays clean, but scripts that run `./target/release/<app>` (as on GitHub) couldn't find it ("No such file or directory"). CachyPlay's release self-test and Stream Preflight's self-test ("the program wasn't built") failed this way. While a check runs, `./target` now leads to the cache, and it's removed when the check ends, so it's never committed. If the project has a real `./target` of its own, that one is used.
- **"Looks like a font difference" only when it is one.** It's now said only when tests actually failed and their output mentions text that doesn't fit ("text cut off", "doesn't fit", a missing glyph). A build or tool problem, like Stream Preflight's "the program wasn't built", is no longer called a font difference.
- **Cleaner repo names from zip names.** Words like "source", "src", "code", "project", "full", "complete" or "files" at the end are dropped, so "Gimbot 0.1.0 beta.14 source.zip" becomes `gimbot` for a new project (an existing Gimbot repo was already matched in 0.2.0-beta.4).

## [0.2.0-beta.4] - 2026-11-27

### Fixed
- **No "closed unexpectedly" notice after an update,** even when updating from a version that didn't clear its "running" mark before restarting (0.2.0-beta.2 and older): the hand-over from the version you just updated from isn't a crash.
- **A zip with a longer name goes to the existing project.** "gimbot-v0.4.2-house-standard.zip" or "Gimbot_fixed_fonts.zip" now picks your existing Gimbot repo, with its exact spelling, instead of making up a new, longer repo name. It matches names in your workspace and on GitHub; the longest match wins, and "gimbotics" isn't mistaken for "gimbot".

## [0.2.0-beta.3] - 2026-11-27

Fixes from the first day of beta.2.

### Fixed
- **Copy buttons work again.** Since the move to egui 0.37, clipboard support is a separate switch that wasn't on, so every Copy button did nothing. A test now checks it stays on. Web links open again too.
- **Cancel stops a running check straight away.** Cancel and the time limit only stopped the check script itself, while the programs it started (cargo, rustc, the tests) kept running until they finished. Now they stop too.
- **Updating no longer looks like a crash.** After an update, the new version thought the old one had closed unexpectedly, and Health marked "Settings & state" as broken. Quitting after an uninstall had the same problem.
- **Reports keep the reason a check script gives.** When a project's own check script ends with its verdict (for example "Check failed: the release build fails its quick self-test"), the few lines before it, which usually say why, are kept in the log and the bug report.

### Changed
- **"Only GitHub's fonts" matches GitHub's machine more closely:** DejaVu, Liberation and Noto Color Emoji (each when installed here), not DejaVu alone. Any other font name still falls back to DejaVu Sans, as on GitHub.

## [0.2.0-beta.2] - 2026-11-27

Checks that catch font problems before GitHub does, a clear view of which zip you loaded, and the exact House Standard v1.3 colours.

### Added
- **Only GitHub's fonts** (Settings → Checks, on by default). GitHub steps run with just the DejaVu fonts GitHub's Ubuntu machine has, with the same fallbacks: any other font name becomes DejaVu Sans. Text that only fits with your own fonts now fails here too, before you push. Fonts a project bundles and loads itself still work, as they do on GitHub.
- **Font failures are named.** When a failure looks like text not fitting ("text cut off" and similar) under GitHub's fonts, the checks card says "looks like a font difference", explains why, and Copy for AI asks the project to bundle its fonts and let text shorten with a tooltip.
- **DejaVu fonts in Your tools,** with Install missing tools when they're not installed (`ttf-dejavu`).
- **Which zip you loaded:** the Stage card shows the zip's size and when it was saved, and the log records them too.
- **"This is the same zip as last time"** when the zip you load is byte for byte the one you last staged for that project.
- **"There's a newer copy of this download beside it"** when the browser saved a later copy, such as `name(1).zip`, with a button to use it.

### Changed
- **House Standard v1.3 colours, exactly:** the navy neutrals for both themes from the colour table. StowLock's accent stays emerald.
- **The contrast test checks every text colour on every surface** (background, sidebar, card, control and hover) in both themes: text at least 12.3:1, muted at least 5.0:1, accent and status colours at least 4.5:1. It also checks filled buttons: ink at least 7.2:1 in dark, white at least 5.1:1 in light.
- **Family details:**
  - Cards have a faint emerald edge.
  - The card that's working, or holds the control you're typing in, gets small emerald corner brackets.
  - The single main action has a soft glow.
  - Corners are 8, 12 and 16 px only, and pop-ups have the same faint edge.
- **The icon's background is #0C1016 with a thin emerald edge at 35 %.**

## [0.2.0-beta.1] - 2026-11-27

The family look, keyboard shortcuts and a tour, a newer egui underneath, and checks that behave more like GitHub.

### Fixed
- **Each workflow job gets its own fresh setup,** as on GitHub's separate machines: its own clean home folder and its own Python environment. One job can't leave anything behind for another.
- **One failing job no longer stops the others.** Only the rest of the failing job is skipped (and listed as "Not run"). The other jobs still run, and the result says how each job went, for example "jobs: test failed, rust passed".
- **Copying from the checks card hides private things,** the same way bug reports do. "Copy output" copies the result and output with your name, folders and other private things hidden. The checks text can no longer be copied by selecting it with the mouse, which would have skipped the hiding.
- A few symbols drew as empty boxes. Every symbol the app uses is now checked against its fonts by a test.
- **Every text field and dropdown has a name a screen reader can say** (several in Settings and Stage had none). A test now checks every screen.
- **A test failing inside a Rust library is no longer called "specific to this computer".** Paths under `~/.cargo` and `~/.rustup` are where libraries and toolchains live, so they say nothing about your computer.

### Added
- **Help menu** at the bottom of the sidebar: find a command, keyboard shortcuts, the tour, bug report, check for updates, and the version.
- **Keyboard shortcuts:** Ctrl+K finds any command by typing. Ctrl+1 to Ctrl+5 go to Stage, Projects, History, Health and Bug report. Ctrl+, opens Settings, Ctrl+O opens a zip, F1 lists every shortcut, and Esc closes the palette, the list or the tour.
- **A short tour** of the window. It starts by itself only on a new install; if you're upgrading, you can take it any time from Help.

### Changed
- **House Standard v1.3 colours:** a navy base with StowLock's emerald (#34D399 dark, #047857 light). Filled buttons use ink text in dark mode and white in light. Every text colour is tested for at least 4.5:1 contrast in both themes, including on hovered rows.
- **A bolder icon that still reads at 16 px:** a bigger keyhole, a thicker lid line, no small teeth, and a navy background.
- **The bug report's main actions are Save… and Copy.** "Keep a copy" and "Open on GitHub…" come after them, and GitHub still asks first because issues are public.
- **egui 0.31 → 0.37** (the toolkit StowLock is drawn with).
- **The window's code is split into smaller files** (Stage, Projects, Health, Settings, the action bar and so on). Nothing changes in use; all the click-through tests pass unchanged.
- Settings files move to layout version 2, migrated on their own.

## [0.1.0-beta.11] - 2026-11-27

Fixes from real use, one-click tool installs, and a sturdier core.

### Fixed
- **Checks no longer reuse an old build of your project.** Each check starts with a fresh Python environment, as GitHub does (pip's download cache keeps it quick). A cached environment could keep an older build of a project, so a test comparing versions failed only here.
- **Your installed programs no longer stand in for the project being checked.** During GitHub steps, `~/.local/bin` and `~/.cargo/bin` come after the system's folders, so an installed copy of an app can't be found before the freshly built one. StowLock's own tools folder comes last, so a copy it built earlier never hides the version you installed.
- **The daily Rust check reads rustup's answer whatever its wording, capitals or colours** (it said "Couldn't check Rust" with rustup 1.29).
- **The real missing tool is named.** When a check script prints a `sudo pacman -S …` line, those packages are named, never an earlier "Install Rust" step.
- **Reports show a check script's whole missing-tools list,** and call a step that only couldn't run here "Couldn't run here", not a failing command.
- Setting up Rust for the first time says "Rust set up (1.100.0)".
- **A possible secret the scan finds isn't reported as a StowLock bug:** it's in the project's files, so the report no longer offers a "fix StowLock" AI prompt for it.
- **StowLock's own source must pass its own secret scan** (a permanent test). A redaction test held a token-shaped example and blocked the push of this very release.

### Added
- **Your tools,** in Health: what the family's checks use (Rust through rustup, shellcheck, cargo-audit, cargo-deny, minisign, git, gh), which are installed, and their versions.
- **Install missing tools:** one button, in Your tools and on checks that couldn't run, that installs exactly what's missing with pacman after you approve your desktop's normal password prompt. Without a password prompt, it shows the command to copy instead.
- **Desktop notifications** when a push or GitHub's build finishes, while StowLock isn't the window in front (Settings → Updates; on by default).
- **`stowlock --report`** saves a bug report to a file (private things hidden), for when the window won't open.
- **The one-line installer has the standard options:** `--beta` (the default for now), `--stable`, `--version X`, `--uninstall`, `--no-launch` and `--from-source`. It checks the release's signature too, when minisign is installed. Without options it now opens StowLock when it's done. `STOWLOCK_CHANNEL` still works.
- **"Closed unexpectedly" is noticed even when nothing could be recorded** (the system stopped StowLock, it ran out of memory, the power went). The notice has Report and Dismiss. Crash reports from the last 10 sessions are kept.

### Changed
- **Updates no longer need curl.** StowLock downloads with its own HTTPS client, which uses your system's certificates and proxy settings (including `NO_PROXY`) and retries passing network problems. If the system's DNS doesn't answer, it asks a DNS-over-HTTPS service (1.1.1.1, then 8.8.8.8), sending only the host name. Private repos still update through your gh sign-in.
- **A new version must pass `--self-test --quick`** (it starts, loads its resources and reads settings, in seconds) before it replaces the current one. CI checks this on every push.
- **Settings have a version number and migrate themselves** when a future version changes them. A backup is kept at most every 15 minutes (the newest 5), and a damaged settings file falls back to the newest backup.
- **Bug report placeholders follow the House Standard:** `~`, `<user>`, `<host>`, `<ip>`, `<mac>`, `<secret>`, `<steamid>`, plus StowLock's own `<email>`, `<repo-N>`, `<account-N>`, `<workspace>` and `<serial>`. Windows-style home paths (`Z:\home\…`) are hidden too, and version numbers are never mistaken for IP addresses.

## [0.1.0-beta.10] - 2026-11-27

Checks that tell the truth, re-runs from StowLock, and safer releases.

### Fixed
- **Exit code 3 from a project's `scripts/check.sh` means "tools missing", not "failed"** (the House Standard). The result says "Can't run here", shows the script's full list of missing tools and its `sudo pacman -S --needed …` command, and the push isn't blocked. Before, it read as a failure with the list hidden.
- **No AI prompt when nothing failed.** The bug report only includes one when there's failure output to show.
- **Missing tools are named correctly,** whatever the wording ("is needed (found: none)", "isn't installed", "no such command"). A note no longer blames a GitHub-only install step when the output names the tool.
- **rustup without a chosen Rust** says so ("run: rustup default stable") instead of "rustc: not installed".
- **A project whose workflow can't run here still gets checked:** when it has `scripts/check.sh`, StowLock runs that. It never says "no tests" when the workflow has steps; it lists what only GitHub runs.
- **Clearer step counts:** jobs that run only on GitHub (an Arch container, macOS) are named instead of counted as steps not run ("Ran 8 of 10 GitHub steps here · "Arch" runs only on GitHub").
- **A lint failure counts as a real failure** ("could not compile"), with no misleading notes.
- **Staging the same zip again doesn't pile up saved attempts.** An identical attempt is kept once.

### Added
- **Re-run on GitHub** in the failed-build card: re-runs only the failed jobs, and StowLock watches again. **Check again** picks up a re-run started on GitHub. When the log shows a download or network error, the card says it's probably a passing GitHub problem and suggests the re-run first.
- **Tools a workflow installs with Cargo** (`cargo install cargo-audit --locked`) are installed here too, in StowLock's own shared tools folder, unless you already have them. `${{ env.NAME }}` values in tool-install steps are filled in, so pinned tools install as intended.
- **Rust update notice.** Once a day StowLock asks rustup whether a newer stable Rust is out, and offers **Update Rust** (it runs `rustup update` in the background). Settings → Updates shows your Rust, with Check Rust. The checks card says when your Rust is older than the one GitHub uses.
- **Check caches:** Settings → Checks shows how much space they use, with **Clear**. A project's cache is removed after 30 days without a check.

### Changed
- **Rust follows the newest stable release** (`rust-toolchain.toml`: `channel = "stable"`) on GitHub and, with rustup, on your computer.
- **`scripts/check.sh` follows the House Standard:** it checks every tool first and lists all the missing ones with the install command, and exits 0 (passed), 1 (a check failed) or 3 (only tools missing). New section: **sign**, a signing dry run.
- **Releases are safer:**
  - The signing secret's shape is checked in seconds, before any building. It says exactly what's wrong (only one line, the public key, a password-protected key) without printing it.
  - Signing lives in one script, `scripts/sign.sh`, used by the release and by a **signing dry run on every push**, so a broken signing step shows up on an ordinary push.
  - GitHub's machine is pinned to **Ubuntu 24.04** instead of "latest", so it only changes when we change it.

## [0.1.0-beta.9] - 2026-11-26

The first signed release. From here on, StowLock only installs updates that are signed with its own key.

### Added
- **Signed updates.** Every release's checksum list (`SHA256SUMS`) is signed with minisign in the release workflow, which fails before building if the signing secret is missing and checks the signatures against both public keys before anything is published. StowLock builds in two public keys, a primary and an offline backup, and accepts a signature from either.
- **StowLock refuses an update unless the checksum and the signature are both valid,** and the signature was made for that exact version (so an older signed release can't be passed off as a newer one). A release without a signature counts as "not available yet". Going back to the previous version still works, because it uses the copy kept on your computer.
- The self-test also checks that both signing keys are built in and that an unsigned download is refused.

### Notes
- This release is installed by the previous version's checksum-only updater; the signature check starts with the next release.
- The old `stowlock-linux-x86_64.sha256` file is still published (now signed too), so versions up to 0.1.0-beta.8 and the one-line installer keep working. It will stay until no supported version needs it; the cut-off will be noted here.

## [0.1.0-beta.8] - 2026-11-26

### Changed
- **GitHub steps run like GitHub's clean machine.** They get a fresh home folder and none of your desktop session's settings (display, theme, scaling, session bus), so tests don't pick up your own settings, app data or desktop. Tool caches (Rust, pip, npm, Go) are kept, so checks stay fast. You can turn this off in Settings → Checks.
- **When a project's release workflow publishes its own release, StowLock pushes the tag only** and shows "GitHub is building and publishing v1.2.0". Projects without such a workflow work as before.
- StowLock's own release workflow now creates a draft release with the CHANGELOG notes, attaches the files, then publishes, so a release is never visible without its files.
- **A step that can't run here no longer stops the others.** If one GitHub step needs a tool this computer doesn't have (shellcheck, say), StowLock notes it and runs the remaining steps. When everything that ran passed, the result is "Passed · 1 step can't run here (needs `shellcheck`; GitHub runs it)", and the install command is shown as optional. Before, the whole check read "Skipped" and the install command read like an order.
- Steps that write to GitHub's own files (`$GITHUB_PATH`, `$GITHUB_ENV`, `$GITHUB_OUTPUT`) are recognised as GitHub-only instead of failing here.
- **Tools a workflow installs with pip are installed here too,** in StowLock's own Python environment (for example the pinned `shellcheck-py`), so the checks that need them run on this computer instead of being skipped.
- A project's own check script that stops because a tool "isn't installed" (or "no such command") counts as "can't run here", with the project's own install advice, unless something really failed first (failed tests, a compile error, a formatting diff).
- Terminal colour codes no longer end up in logs and bug reports.
- Bug reports no longer mistake version numbers like `0.11.0.1` for IP addresses.
- Bug reports hide your home folder path even when it contains "stowlock" (it was missed when StowLock checked its own repo in its fresh home).
- **CI must pass first time (House Standard v1.2).** All checks live in `scripts/check.sh`. CI and the release workflow run its sections one by one (format, lint with warnings as errors, tests, release build, self-test, shell scripts with `sh -n` + shellcheck), so a local pass means a GitHub pass and a failure names what broke. The Rust toolchain (1.97.0, in `rust-toolchain.toml`) and shellcheck (0.11.0.1) are pinned. The release workflow also checks that the tag, Cargo.toml and the newest CHANGELOG entry agree, and deletes its own unfinished draft if anything fails.

### Fixed
- **Failures that look specific to this computer are flagged,** for example a test finding a running copy of the app or a path in your home folder. Copy for AI then asks to fix the tests' dependence on the machine, not the app's behaviour.
- The note "this step comes after a step only GitHub can run" only appears when that step could be the cause. It no longer appears when the tests ran and most of them passed.
- pytest's short summary ("5 failed, 1154 passed in 116s") now shows in the check result.
- In bug reports, every "lines left out" note keeps its time.

## [0.1.0-beta.7] - 2026-11-26

### Fixed
- **A missing tool no longer counts as your tests failing.** When a GitHub step needs a command that isn't installed here (exit code 127, for example `pytest`), Stage & check says "Can't run here", names the command and shows how to install it. The push isn't blocked: GitHub runs the step with everything installed, and StowLock watches the build. (Before beta.5, StowLock skipped pytest when it wasn't installed; matching GitHub's steps lost that.)
- A step that checks the result of an install step only GitHub can run (for example, a Qt library check after `apt-get install`) is marked "Can't run here" when it fails for something missing, instead of "your tests failed". A different failure after such a step still fails, with a note.
- **The AI fix prompt uses only the step that just failed.** It no longer includes output from earlier runs. Check output now shows earlier steps as one line each and the failing step in full.
- **Bug reports no longer reveal part of a private repo name** when one repo name contains another (for example `name` and `name-Preflight`). Repo names are matched whole and longest first, so each repo keeps one label.
- Bug reports keep the lines that explain a failure ("command not found", "No module named …", missing libraries). The rest of your project's output stays private.
- Logs show a GitHub step's name ("[test] Tests") instead of its whole script.
- Quick commands are timed correctly (they all showed about 26 ms) and finish without the extra wait.

### Changed
- **Python packages are installed the way GitHub does.** Steps like `pip install -r requirements.txt` now run here too, in StowLock's own Python environment for the project, never system-wide. Later steps use that environment.

## [0.1.0-beta.6] - 2026-11-26

### Changed
- **The "Existing…" repo menu lists only repos that are on GitHub right now.** It reloads when you open it, when StowLock comes back to the front, and after every push, and has a reload button. If GitHub can't be reached it says so and the list may be out of date. Folders on this computer only stand in when GitHub's list couldn't be loaded at all.

### Added
- **Projects flags folders whose repo was deleted on GitHub** ("Not on GitHub anymore"), with Remove the folder (moved to the Trash), Push it again as a new repo (keeps the folder's history), or Keep it.

### Fixed
- A zip whose repo was deleted on GitHub is no longer treated as an update (which failed with "repository not found"). StowLock says the repo was deleted and offers to create it again or use another name.

## [0.1.0-beta.5] - 2026-11-25

### Added
- **One flow from zip to release.** The version (and Stable or Beta) is read from the zip's own files. When the checks pass, the review window opens by itself. After pushing a new StowLock release, StowLock offers to update to it.
- **Latest on GitHub** beside the version box, with one-click **Next fix** and **Next feature**.
- **Older-version warning.** A version that counts as older than one already released (for example `v0.1.1-beta.1` after `v0.1.1`) is flagged, with one-click fixes. The review window says **Who gets this**, and an older version needs a "Push it anyway" tick.
- **Watches GitHub's build after every push:** live status, and on failure the failing step, Open the build log, Copy for AI, Delete the release and tag, or Keep it. A build that passed here but failed on GitHub is called out.
- **Checks that match GitHub's.** When a project has GitHub workflows, Stage & check runs their steps with the same commands and settings, and lists the steps only GitHub can run (installs, publishing, other systems). Optional exact mode runs them with `act` (needs Docker). Both are in Settings → Checks.
- **Clean up failed releases.** If the tag reached GitHub but the release didn't, choose Finish the release or Remove the tag. History has **Delete release…** (type the tag to confirm; the code stays).
- The one-line install is now at the very top of the README.

### Changed
- The update section explains itself: it tells Stable users when a newer beta exists and how to switch, and explains when GitHub's newest release counts as older than yours.
- Updates only offer releases that have the app attached, so a release whose build failed is never offered.

### Fixed
- A tag created locally is removed again if pushing it fails.

## [0.1.0-beta.4] - 2026-11-24

### Added
- **Push review:** a "Ready to push" window shows where the push goes, new or update, public or private, the version, what changed and the check results. The confirm button says exactly what it will do ("Push v0.2.0 to my-app") and ignores clicks for half a second, so a double-click can't push. New public repos need an "I understand this will be public" tick.
- A status label beside the push button: "Run checks first", "Blocked: …" or "Ready to push". After a push: View on GitHub and Stage another zip.
- **Copy for AI** when a project's tests fail: the failed tests and their messages, with a request to fix the project, ready to paste.
- Release notes come from the project's `CHANGELOG.md` section for the version, when there is one.
- `stowlock --update` checks for and installs a newer version from a terminal.
- Settings shows when StowLock last checked for updates and the newest version on GitHub.

### Changed
- **Graphite and emerald colours** in light and dark. Every text colour meets 4.5:1 contrast on every background, checked by a test.
- Updates download over plain HTTPS, so they work before you sign in to GitHub. For a private repository they fall back to your GitHub sign-in.
- Update errors say what's wrong (private repo, rate limit, no connection) instead of "error 404".
- The install command and `--install` give the exact PATH fix for your shell (for fish: `fish_add_path ~/.local/bin`).

### Fixed
- The AI fix prompt for a project's failing tests is about the project, not StowLock.
- Bug reports keep the failure message itself ("assertion failed …"), mark only failures as warnings, give one short note per command instead of blank lines and "[1 line left out]" markers, and show a repeated failure once.
- Health records Settings and the editor when you use them.

### Quality
- Automated click-through tests drive the real app: every screen, the theme and update channel, Stage & check, the review window's safeguards, the push and History.
- The Arch Linux test job builds and installs the AUR package with Arch's own tools.

## [0.1.0-beta.3] - 2026-11-24

### Added
- New design: a sidebar with Stage, Projects, History, Health, Bug report and Settings; Inter font and Lucide icons; light and dark themes that follow your desktop.
- One-line install: `curl -fsSL https://raw.githubusercontent.com/Matt-B-007/StowLock/main/install.sh | sh`.
- Update channel (Stable or Beta), "What's new" in the update notice, and going back to the previous version (Settings, or `stowlock --rollback`), offered automatically after a crash.
- Saved earlier attempts in Projects, with Restore and Delete.
- AUR package files with every release, and an Arch Linux test job.
- Safer next steps when tests fail, and the failed tests named in the summary.

### Changed
- Bug reports hide private details wherever they appear, leave out your project's file names and test chatter, hide your typed note, and accept your own words to hide.
- Build files are kept between checks of the same project, so re-checks are faster.

### Fixed
- No "tag already exists" warning right after a successful push.
- Health no longer blames StowLock for a project's failing tests or for safety refusals.
- Opening a newer copy while an older one is open now offers to switch.

## [0.1.0-beta.2] - 2026-11-23

### Added
- Download a bug report as a .txt file, named with the date and time.
- The version is read from the zip for Archive Only.

### Fixed
- Repo names with capital letters work, and existing repos keep their exact name.
- Layout: nothing overlaps at any window size.
- Loading a fixed zip after a failed check no longer gets stuck on "unsaved changes".
- Tests pass with newer git versions and on fast machines.

## [0.1.0-beta.1] - 2026-11-23

- First beta.
