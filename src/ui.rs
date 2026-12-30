// SPDX-License-Identifier: GPL-3.0-or-later
//! Words shared by the screens: the icon font's glyphs, how a step or a job
//! is doing, and what each looks like (ui/*.slint draws them).

/// Lucide's glyphs (assets/fonts/lucide.ttf); not all are in use at once.
#[allow(dead_code)]
pub mod icon {
    pub const UPLOAD: &str = "\u{e19e}";
    pub const LAYERS: &str = "\u{e529}";
    pub const HISTORY: &str = "\u{e1f5}";
    pub const ACTIVITY: &str = "\u{e038}";
    pub const BUG: &str = "\u{e20c}";
    pub const SLIDERS: &str = "\u{e29a}";
    pub const CHECK: &str = "\u{e06c}";
    pub const PACKAGE: &str = "\u{e129}";
    pub const FOLDER: &str = "\u{e0d7}";
    pub const X: &str = "\u{e1b2}";
    pub const CIRCLE_HELP: &str = "\u{e082}";
    pub const KEYBOARD: &str = "\u{e284}";
    pub const SEARCH: &str = "\u{e151}";
    pub const TIMER: &str = "\u{e1e0}";
    pub const SHIELD_ALERT: &str = "\u{e1fe}";
    pub const CIRCLE_CHECK: &str = "\u{e226}";
    pub const CIRCLE_ALERT: &str = "\u{e077}";
    pub const TRIANGLE_ALERT: &str = "\u{e193}";
    pub const REFRESH: &str = "\u{e145}";
    pub const EXTERNAL: &str = "\u{e0b9}";
    pub const COPY: &str = "\u{e09e}";
    pub const DOWNLOAD: &str = "\u{e0b2}";
    pub const SAVE: &str = "\u{e14d}";
    pub const TRASH: &str = "\u{e18e}";
    pub const ROTATE_CCW: &str = "\u{e148}";
    pub const FOLDER_OPEN: &str = "\u{e247}";
    pub const PLAY: &str = "\u{e13c}";
    pub const TERMINAL: &str = "\u{e181}";
    pub const INFO: &str = "\u{e0f9}";
    pub const ARROW_UP: &str = "\u{e07b}";
    pub const SHIELD: &str = "\u{e1ff}";
    pub const TAG: &str = "\u{e17f}";
    pub const BRANCH: &str = "\u{e0e2}";
    pub const ARCHIVE: &str = "\u{e041}";
    pub const USER: &str = "\u{e19f}";
    pub const CHEVRON: &str = "\u{e06f}";
    pub const CHEVRON_LEFT: &str = "\u{e06e}";
    pub const PLUS: &str = "\u{e13d}";
    pub const UNDO: &str = "\u{e2a1}";
    pub const SUN: &str = "\u{e178}";
    pub const MOON: &str = "\u{e11e}";
    pub const MONITOR: &str = "\u{e11d}";
    pub const FILE_TEXT: &str = "\u{e0cc}";
    pub const CIRCLE: &str = "\u{e076}";
    pub const CIRCLE_X: &str = "\u{e084}";
    pub const PEN: &str = "\u{e172}";
    pub const EYE_OFF: &str = "\u{e0bb}";
    pub const LOG_OUT: &str = "\u{e10e}";
}

/// Where a step of the flow is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Flow {
    Todo,
    Active,
    Done,
    Failed,
    /// Stopped by you before it finished.
    Stopped,
    /// Left out (checks turned off, or nothing to build).
    Skipped,
}

impl Flow {
    /// The step's look in the rail (ui/doc.slint).
    pub fn state(self) -> &'static str {
        match self {
            Flow::Todo => "todo",
            Flow::Active => "current",
            Flow::Done => "done",
            Flow::Failed => "failed",
            Flow::Stopped => "stopped",
            Flow::Skipped => "skipped",
        }
    }
}

/// How a job is doing, for its row on the checks card.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lane {
    Waiting,
    Running,
    Passed,
    Failed,
    CantRun,
    GitHubOnly,
    /// Ran; its result shows when every job has finished.
    Finished,
    /// You stopped the checks before or while it ran.
    Stopped,
    /// Left out of a re-check of another job; no result yet.
    NotRun,
}

impl Lane {
    /// The lane's look (ui/controls.slint).
    pub fn state(self) -> &'static str {
        match self {
            Lane::Waiting | Lane::NotRun => "waiting",
            Lane::Running => "running",
            Lane::Passed => "passed",
            Lane::Failed => "failed",
            Lane::CantRun => "skipped",
            Lane::GitHubOnly => "github",
            Lane::Finished => "finished",
            Lane::Stopped => "cancelled",
        }
    }
}
