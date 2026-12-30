// SPDX-License-Identifier: GPL-3.0-or-later
//! The window (ui/app.slint) and the app behind it: each frame the app
//! describes its screens as rows (src/doc.rs), and only the rows that
//! changed are handed to Slint, so a field you're typing in keeps its
//! place. Clicks, typing and keys come back as events for the next frame.

slint::include_modules!();

use crate::doc::{Events, ItemSpec, RowSpec};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Wakes the window from another thread: a job finished, a message came.
#[derive(Clone)]
pub struct Waker(Arc<dyn Fn() + Send + Sync>);

impl Waker {
    pub fn new(f: impl Fn() + Send + Sync + 'static) -> Self {
        Waker(Arc::new(f))
    }
    /// One that does nothing (tests poll instead).
    #[cfg(test)]
    pub fn none() -> Self {
        Waker(Arc::new(|| {}))
    }
    pub fn wake(&self) {
        (self.0)()
    }
}

impl std::fmt::Debug for Waker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Waker")
    }
}

/// A key pressed while StowLock had the keyboard.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyPress {
    pub text: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyPress {
    /// Is this `key` (a letter, or one of Slint's key names) with Ctrl?
    pub fn is(&self, key: &str, ctrl: bool) -> bool {
        self.ctrl == ctrl && self.text.eq_ignore_ascii_case(key)
    }
}

/// Names for the special keys (Slint sends them as private characters).
#[allow(dead_code)]
pub mod keys {
    pub const ESCAPE: &str = "\u{1b}";
    pub const ENTER: &str = "\n";
    pub const TAB: &str = "\t";
    pub const UP: &str = "\u{F700}";
    pub const DOWN: &str = "\u{F701}";
    pub const LEFT: &str = "\u{F702}";
    pub const RIGHT: &str = "\u{F703}";
    pub const F1: &str = "\u{F704}";
    pub const F5: &str = "\u{F708}";
}

/// What the window tells the app at the start of a frame.
#[derive(Debug, Clone, Default)]
pub struct FrameIn {
    pub page_width: f32,
    pub window_width: f32,
    pub window_height: f32,
    pub system_dark: bool,
    pub focused: bool,
    pub hovering_files: bool,
    pub dropped: Vec<PathBuf>,
    pub keys: Vec<KeyPress>,
    pub close_requested: bool,
    /// A text field has the keyboard (a pop-up waits; a notice shows).
    pub typing: bool,
}

/// A pop-up over the page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Modal {
    pub title: String,
    pub width: f32,
    /// It asks a choice: Esc and the cross don't close it.
    pub sticky: bool,
    pub rows: Vec<RowSpec>,
    /// What closing it means (an id clicked when Esc or the cross is used).
    pub close_id: String,
}

/// Something the window should do.
#[derive(Debug, Clone, PartialEq)]
pub enum WindowCmd {
    Close,
    Focus,
}

/// What the app shows this frame.
#[derive(Debug, Clone, Default)]
pub struct Screen {
    pub title: String,
    pub version: String,
    pub side: Vec<RowSpec>,
    pub side_bottom: Vec<RowSpec>,
    pub main: Vec<RowSpec>,
    pub subnav: Vec<RowSpec>,
    pub aside: Vec<RowSpec>,
    pub bar: Vec<RowSpec>,
    pub modal: Option<Modal>,
    /// A small card in the corner (a project ready while you're typing).
    pub notice: Vec<RowSpec>,
    pub toast: Option<(String, f32)>,
    pub light: bool,
    pub plain: bool,
    pub drop_hover: bool,
    /// Scroll the page back to its top.
    pub scroll_top: bool,
    /// Bring this section's anchor (doc::Doc::anchor) to the top.
    pub jump: Option<String>,
    pub cmds: Vec<WindowCmd>,
    /// Some key this frame was used (so it isn't passed on).
    pub key_used: bool,
}

impl Screen {
    /// Every row on screen (pop-up first), for tests.
    #[cfg(test)]
    pub fn all_rows(&self) -> impl Iterator<Item = &RowSpec> {
        self.modal
            .iter()
            .flat_map(|m| m.rows.iter())
            .chain(self.side.iter())
            .chain(self.side_bottom.iter())
            .chain(self.subnav.iter())
            .chain(self.main.iter())
            .chain(self.aside.iter())
            .chain(self.bar.iter())
    }
}

/// The app behind the window.
pub trait Frames {
    fn frame(&mut self, ev: &mut Events, input: FrameIn) -> Screen;
    /// How soon the next frame is wanted with nothing happening (a countdown
    /// ticking, a slow heartbeat).
    fn next_frame_in(&self) -> Duration;
}

fn to_item(i: &ItemSpec) -> Item {
    Item {
        kind: i.kind.into(),
        text: i.text.as_str().into(),
        sub: i.sub.as_str().into(),
        icon: i.icon.as_str().into(),
        id: i.id.as_str().into(),
        value: i.value.as_str().into(),
        tip: i.tip.as_str().into(),
        tone: i.tone.into(),
        style: i.style.into(),
        on: i.on,
        enabled: i.enabled,
        fraction: i.fraction,
        size: i.size,
        options: ModelRc::new(VecModel::from(
            i.options
                .iter()
                .map(|s| SharedString::from(s.as_str()))
                .collect::<Vec<_>>(),
        )),
    }
}

fn to_row(r: &RowSpec, items: ModelRc<Item>) -> Row {
    Row {
        kind: r.kind.into(),
        card: r.card.into(),
        tone: r.tone.into(),
        inset: r.inset.into(),
        gap: r.gap,
        indent: r.indent,
        text: r.text.as_str().into(),
        sub: r.sub.as_str().into(),
        value: r.value.as_str().into(),
        id: r.id.as_str().into(),
        on: r.on,
        fraction: r.fraction,
        items,
    }
}

/// One list of rows in the window, kept in step with what the app says.
pub struct Region {
    pub model: Rc<VecModel<Row>>,
    items: Vec<Rc<VecModel<Item>>>,
    last: Vec<RowSpec>,
}

impl Default for Region {
    fn default() -> Self {
        Region {
            model: Rc::new(VecModel::default()),
            items: Vec::new(),
            last: Vec::new(),
        }
    }
}

impl Region {
    pub fn model_rc(&self) -> ModelRc<Row> {
        ModelRc::from(self.model.clone())
    }

    /// Change only what changed. Rows and the things in them are matched by
    /// what they are (their kind and control names), not by where they sit,
    /// so a line appearing above a button, or a spinner beside it, doesn't
    /// rebuild the button: a click in progress, and keyboard focus, survive.
    pub fn sync(&mut self, rows: &[RowSpec]) {
        let old_keys: Vec<String> = self.last.iter().map(row_key).collect();
        let new_keys: Vec<String> = rows.iter().map(row_key).collect();
        let mut at = 0; // where we are in the model
        for step in diff(&old_keys, &new_keys) {
            match step {
                Step::Keep(o, n) => {
                    let old = &self.last[o];
                    let new = &rows[n];
                    if old != new {
                        let im = &self.items[at];
                        sync_items(im, &old.items, &new.items);
                        let mut oh = old.clone();
                        let mut nh = new.clone();
                        oh.items.clear();
                        nh.items.clear();
                        if oh != nh {
                            self.model
                                .set_row_data(at, to_row(new, ModelRc::from(im.clone())));
                        }
                    }
                    at += 1;
                }
                Step::Remove(_) => {
                    self.model.remove(at);
                    self.items.remove(at);
                }
                Step::Insert(n) => {
                    let im = Rc::new(VecModel::from(
                        rows[n].items.iter().map(to_item).collect::<Vec<_>>(),
                    ));
                    self.model
                        .insert(at, to_row(&rows[n], ModelRc::from(im.clone())));
                    self.items.insert(at, im);
                    at += 1;
                }
            }
        }
        self.last = rows.to_vec();
    }
}

/// What a row is, for matching it with last frame's: its kind, name and the
/// controls in it (not its words, which change as things run).
fn row_key(r: &RowSpec) -> String {
    let mut k = format!("{}|{}|{}", r.kind, r.card, r.id);
    for i in r.items.iter().filter(|i| !i.id.is_empty()) {
        k.push('|');
        k.push_str(&i.id);
    }
    k
}

fn item_key(i: &ItemSpec) -> String {
    format!("{}|{}", i.kind, i.id)
}

/// The items of a row brought in step, keeping the ones that stayed.
fn sync_items(im: &VecModel<Item>, old: &[ItemSpec], new: &[ItemSpec]) {
    let ok: Vec<String> = old.iter().map(item_key).collect();
    let nk: Vec<String> = new.iter().map(item_key).collect();
    let mut at = 0;
    for step in diff(&ok, &nk) {
        match step {
            Step::Keep(o, n) => {
                if old[o] != new[n] {
                    im.set_row_data(at, to_item(&new[n]));
                }
                at += 1;
            }
            Step::Remove(_) => {
                im.remove(at);
            }
            Step::Insert(n) => {
                im.insert(at, to_item(&new[n]));
                at += 1;
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Step {
    Keep(usize, usize),
    Remove(usize),
    Insert(usize),
}

/// The steps from `old` to `new` keeping as much as can be kept (longest
/// common run, after the same start and end are set aside).
fn diff(old: &[String], new: &[String]) -> Vec<Step> {
    let mut head = 0;
    while head < old.len() && head < new.len() && old[head] == new[head] {
        head += 1;
    }
    let mut tail = 0;
    while tail < old.len() - head
        && tail < new.len() - head
        && old[old.len() - 1 - tail] == new[new.len() - 1 - tail]
    {
        tail += 1;
    }
    let (o, n) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let mut steps: Vec<Step> = (0..head).map(|i| Step::Keep(i, i)).collect();
    // The middle: a table of the longest common runs.
    let (h, w) = (o.len(), n.len());
    let mut t = vec![0u32; (h + 1) * (w + 1)];
    for i in (0..h).rev() {
        for j in (0..w).rev() {
            t[i * (w + 1) + j] = if o[i] == n[j] {
                t[(i + 1) * (w + 1) + j + 1] + 1
            } else {
                t[(i + 1) * (w + 1) + j].max(t[i * (w + 1) + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < h || j < w {
        if i < h && j < w && o[i] == n[j] {
            steps.push(Step::Keep(head + i, head + j));
            i += 1;
            j += 1;
        } else if j < w && (i == h || t[i * (w + 1) + j + 1] >= t[(i + 1) * (w + 1) + j]) {
            steps.push(Step::Insert(head + j));
            j += 1;
        } else {
            steps.push(Step::Remove(head + i));
            i += 1;
        }
    }
    for k in 0..tail {
        steps.push(Step::Keep(old.len() - tail + k, new.len() - tail + k));
    }
    steps
}

/// The window's lists of rows.
#[derive(Default)]
pub struct Regions {
    pub side: Region,
    pub side_bottom: Region,
    pub main: Region,
    pub subnav: Region,
    pub aside: Region,
    pub bar: Region,
    pub modal: Region,
    pub notice: Region,
}

impl Regions {
    pub fn attach(&self, w: &MainWindow) {
        w.set_side(self.side.model_rc());
        w.set_side_bottom(self.side_bottom.model_rc());
        w.set_main(self.main.model_rc());
        w.set_subnav(self.subnav.model_rc());
        w.set_aside(self.aside.model_rc());
        w.set_bar(self.bar.model_rc());
        w.set_modal(self.modal.model_rc());
        w.set_notice(self.notice.model_rc());
    }
}

/// Everything between the app and the window, on the window's thread.
pub struct Shell<A: Frames> {
    pub app: A,
    pub ev: Events,
    pub regions: Regions,
    pub keys: Vec<KeyPress>,
    pub dropped: Vec<PathBuf>,
    pub hovering: bool,
    pub focused: bool,
    pub close_requested: bool,
    pub last: Screen,
    pub closing: bool,
    last_frame: Instant,
}

impl<A: Frames> Shell<A> {
    pub fn new(app: A) -> Self {
        Shell {
            app,
            ev: Events::default(),
            regions: Regions::default(),
            keys: Vec::new(),
            dropped: Vec::new(),
            hovering: false,
            focused: true,
            close_requested: false,
            last: Screen::default(),
            closing: false,
            last_frame: Instant::now(),
        }
    }

    /// Run a frame and show it. Returns what the app asked of the window.
    pub fn frame(&mut self, w: &MainWindow) -> Vec<WindowCmd> {
        let input = FrameIn {
            page_width: w.get_page_width(),
            window_width: w.get_window_width(),
            window_height: w.get_window_height(),
            system_dark: system_dark(w),
            focused: self.focused,
            hovering_files: self.hovering,
            dropped: std::mem::take(&mut self.dropped),
            keys: std::mem::take(&mut self.keys),
            close_requested: std::mem::take(&mut self.close_requested),
            typing: w.global::<Focus>().get_typing(),
        };
        #[allow(unused_mut)]
        let mut screen = self.app.frame(&mut self.ev, input);
        #[cfg(test)]
        crate::still::screen(&mut screen);
        self.show(w, &screen);
        let cmds = screen.cmds.clone();
        self.last = screen;
        self.last_frame = Instant::now();
        cmds
    }

    fn show(&mut self, w: &MainWindow, s: &Screen) {
        let theme = w.global::<Theme>();
        if theme.get_light() != s.light {
            theme.set_light(s.light);
        }
        if theme.get_plain() != s.plain {
            theme.set_plain(s.plain);
        }
        if w.get_window_title() != s.title.as_str() {
            w.set_window_title(s.title.as_str().into());
        }
        // The version under the name in the sidebar rides on the first row.
        let mut side = s.side.clone();
        if let Some(first) = side.first_mut() {
            if first.sub.is_empty() {
                first.sub = s.version.clone();
            }
        }
        self.regions.side.sync(&side);
        self.regions.side_bottom.sync(&s.side_bottom);
        self.regions.main.sync(&s.main);
        self.regions.subnav.sync(&s.subnav);
        self.regions.aside.sync(&s.aside);
        self.regions.bar.sync(&s.bar);
        self.regions.notice.sync(&s.notice);
        match &s.modal {
            Some(m) => {
                self.regions.modal.sync(&m.rows);
                w.set_modal_title(m.title.as_str().into());
                w.set_modal_width(m.width);
                w.set_modal_sticky(m.sticky);
                w.set_modal_open(true);
            }
            None => {
                if w.get_modal_open() {
                    w.set_modal_open(false);
                }
                self.regions.modal.sync(&[]);
            }
        }
        let (toast, gap) = s.toast.clone().unwrap_or_default();
        if w.get_toast() != toast.as_str() {
            w.set_toast(toast.as_str().into());
        }
        w.set_toast_gap(gap);
        if w.get_drop_hover() != s.drop_hover {
            w.set_drop_hover(s.drop_hover);
        }
        if let Some(j) = &s.jump {
            w.set_jump(format!("anchor:{j}").into());
        } else if s.scroll_top {
            w.set_jump("top".into());
        }
    }

    /// Is a frame due with nothing happening?
    pub fn due(&self) -> bool {
        self.last_frame.elapsed() >= self.app.next_frame_in()
    }
}

/// Is the desktop dark? (Asked of the window; dark when it can't say.)
fn system_dark(w: &MainWindow) -> bool {
    use slint::winit_030::{winit, WinitWindowAccessor};
    w.window()
        .with_winit_window(|ww| ww.theme().map(|t| t == winit::window::Theme::Dark))
        .flatten()
        .unwrap_or(true)
}

/// Copy text to the clipboard.
pub fn copy_text(text: &str) {
    // The clipboard is held by a thread that keeps it alive a while, as
    // X11 and Wayland hand it out only while its owner is there.
    let text = text.to_string();
    std::thread::spawn(move || {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            #[cfg(target_os = "linux")]
            {
                use arboard::SetExtLinux;
                let _ = cb
                    .set()
                    .wait_until(Instant::now() + Duration::from_secs(60))
                    .text(text);
            }
            #[cfg(not(target_os = "linux"))]
            let _ = cb.set_text(text);
        }
    });
}

thread_local! {
    static POKE: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Run the window until it closes. `make` builds the app with a waker that
/// asks for a frame from any thread.
pub fn run<A: Frames + 'static>(
    make: impl FnOnce(Waker) -> A,
    size: Option<(f32, f32)>,
) -> Result<(), String> {
    let w = MainWindow::new().map_err(|e| e.to_string())?;
    if let Some((width, height)) = size {
        w.window().set_size(slint::LogicalSize::new(width, height));
    }
    let pending = Arc::new(AtomicBool::new(false));
    let waker = {
        let pending = pending.clone();
        Waker::new(move || {
            if !pending.swap(true, Ordering::AcqRel) {
                let pending = pending.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    pending.store(false, Ordering::Release);
                    POKE.with(|p| {
                        if let Some(f) = p.borrow().as_ref() {
                            f();
                        }
                    });
                });
            }
        })
    };
    let shell = Rc::new(RefCell::new(Shell::new(make(waker))));
    shell.borrow().regions.attach(&w);

    // One frame, then whatever it asked the window to do.
    let do_frame = {
        let shell = shell.clone();
        let weak = w.as_weak();
        move || {
            let Some(w) = weak.upgrade() else { return };
            // A click handled, then drawn again with its result.
            let cmds = {
                let mut s = shell.borrow_mut();
                let mut cmds = s.frame(&w);
                if s.ev.pending() {
                    cmds.extend(s.frame(&w));
                }
                cmds
            };
            for c in cmds {
                match c {
                    WindowCmd::Close => {
                        shell.borrow_mut().closing = true;
                        let _ = w.hide();
                        let _ = slint::quit_event_loop();
                    }
                    WindowCmd::Focus => {
                        use slint::winit_030::WinitWindowAccessor;
                        w.window().with_winit_window(|ww| ww.focus_window());
                    }
                }
            }
        }
    };
    let do_frame: Rc<dyn Fn()> = Rc::new(do_frame);
    {
        let f = do_frame.clone();
        POKE.with(|p| *p.borrow_mut() = Some(Box::new(move || f())));
    }

    {
        let shell = shell.clone();
        let f = do_frame.clone();
        w.on_act(move |id| {
            shell.borrow_mut().ev.click(id.as_str());
            f();
        });
    }
    {
        let shell = shell.clone();
        let f = do_frame.clone();
        w.on_edit(move |id, value| {
            shell
                .borrow_mut()
                .ev
                .edits
                .insert(id.to_string(), value.to_string());
            f();
        });
    }
    {
        let shell = shell.clone();
        let f = do_frame.clone();
        w.on_key(move |text, ctrl, shift, alt| {
            shell.borrow_mut().keys.push(KeyPress {
                text: text.to_string(),
                ctrl,
                shift,
                alt,
            });
            f();
            shell.borrow().last.key_used
        });
    }
    {
        let shell = shell.clone();
        let f = do_frame.clone();
        w.on_close_modal(move || {
            let id = shell
                .borrow()
                .last
                .modal
                .as_ref()
                .map(|m| m.close_id.clone())
                .unwrap_or_default();
            if !id.is_empty() {
                shell.borrow_mut().ev.click(&id);
                f();
            }
        });
    }
    // Closing the window: the app may ask first (work still running).
    {
        let shell = shell.clone();
        let f = do_frame.clone();
        w.window().on_close_requested(move || {
            if shell.borrow().closing {
                return slint::CloseRequestResponse::HideWindow;
            }
            shell.borrow_mut().close_requested = true;
            f();
            if shell.borrow().closing {
                slint::CloseRequestResponse::HideWindow
            } else {
                slint::CloseRequestResponse::KeepWindowShown
            }
        });
    }
    // Files dropped on the window, and whether it has the focus.
    {
        use slint::winit_030::{winit, WinitWindowAccessor};
        let shell = shell.clone();
        let f = do_frame.clone();
        w.window().on_winit_window_event(move |_, e| {
            match e {
                winit::event::WindowEvent::HoveredFile(_) => {
                    shell.borrow_mut().hovering = true;
                    f();
                }
                winit::event::WindowEvent::HoveredFileCancelled => {
                    shell.borrow_mut().hovering = false;
                    f();
                }
                winit::event::WindowEvent::DroppedFile(p) => {
                    {
                        let mut s = shell.borrow_mut();
                        s.hovering = false;
                        s.dropped.push(p.clone());
                    }
                    f();
                }
                winit::event::WindowEvent::Focused(on) => {
                    shell.borrow_mut().focused = *on;
                    f();
                }
                _ => {}
            }
            slint::winit_030::EventResult::Propagate
        });
    }
    // A heartbeat: countdowns tick, "5 min ago" stays true, the list tidies.
    let timer = slint::Timer::default();
    {
        let shell = shell.clone();
        let f = do_frame.clone();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(200),
            move || {
                let due = shell.try_borrow().map(|s| s.due()).unwrap_or(false);
                if due {
                    f();
                }
            },
        );
    }
    do_frame();
    w.show().map_err(|e| e.to_string())?;
    slint::run_event_loop_until_quit().map_err(|e| e.to_string())?;
    POKE.with(|p| *p.borrow_mut() = None);
    Ok(())
}

/// Draw the window once in memory, with nothing on a screen: the quick
/// self-test (can this build show its interface?). Returns how many pixels
/// aren't the background, as a sign something was drawn.
pub fn draw_offscreen(width: u32, height: u32) -> Result<Vec<u8>, String> {
    use slint::platform::software_renderer::{
        MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
    };
    struct Offscreen(Rc<MinimalSoftwareWindow>);
    impl slint::platform::Platform for Offscreen {
        fn create_window_adapter(
            &self,
        ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
            Ok(self.0.clone())
        }
    }
    let win = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(win.clone()))).map_err(|e| e.to_string())?;
    let w = MainWindow::new().map_err(|e| e.to_string())?;
    let mut regions = Regions::default();
    regions.attach(&w);
    let row = RowSpec {
        kind: "title",
        text: format!("StowLock {}", crate::config::APP_VERSION),
        ..Default::default()
    };
    regions.main.sync(&[row]);
    w.show().map_err(|e| e.to_string())?;
    win.set_size(slint::PhysicalSize::new(width, height));
    let mut buf = vec![PremultipliedRgbaColor::default(); (width * height) as usize];
    win.draw_if_needed(|r| {
        r.render(&mut buf, width as usize);
    });
    let rgba: Vec<u8> = buf
        .iter()
        .flat_map(|p| [p.red, p.green, p.blue, p.alpha])
        .collect();
    if rgba.chunks(4).all(|p| p == &rgba[0..4]) {
        return Err("the window drew nothing".into());
    }
    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_name_the_shortcuts() {
        let k = KeyPress {
            text: "k".into(),
            ctrl: true,
            shift: false,
            alt: false,
        };
        assert!(k.is("K", true));
        assert!(!k.is("K", false));
    }

    #[test]
    fn diff_keeps_what_stayed() {
        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let steps = diff(&v(&["a", "b", "c"]), &v(&["a", "x", "b", "c"]));
        assert_eq!(
            steps,
            vec![
                Step::Keep(0, 0),
                Step::Insert(1),
                Step::Keep(1, 2),
                Step::Keep(2, 3)
            ]
        );
        let steps = diff(&v(&["s", "t", "b"]), &v(&["t", "b"]));
        assert_eq!(
            steps,
            vec![Step::Remove(0), Step::Keep(1, 0), Step::Keep(2, 1)]
        );
        let steps = diff(&v(&["a", "b"]), &v(&["c"]));
        assert_eq!(
            steps.iter().filter(|s| matches!(s, Step::Keep(..))).count(),
            0
        );
        assert_eq!(diff(&v(&[]), &v(&["a"])), vec![Step::Insert(0)]);
        assert_eq!(diff(&v(&["a"]), &v(&[])), vec![Step::Remove(0)]);
    }

    /// A real mouse press and release on a button, with the app drawing
    /// again in between (as it does several times a second while checks
    /// run). The click must get through: a person shouldn't have to click
    /// twice.
    mod clicks_survive_redraws {
        use super::*;
        use crate::doc::Doc;
        use i_slint_backend_testing::ElementHandle;
        use slint::platform::{PointerEventButton, WindowEvent};

        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

        type Build = dyn Fn(&mut Doc, u32);

        fn rows(build: &Build, n: u32) -> Vec<RowSpec> {
            let mut ev = Events::default();
            let mut d = Doc::new("main", &mut ev, 800.0);
            build(&mut d, n);
            d.into_rows()
        }

        /// Press on the button called `name`, redraw with frames 1..=redraws,
        /// release where it now is; true when the click arrived.
        fn click_through(build: &Build, name: &str, redraws: u32) -> bool {
            let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
            i_slint_backend_testing::init_no_event_loop();
            let w = MainWindow::new().expect("the window");
            let regions = Rc::new(RefCell::new(Regions::default()));
            regions.borrow().attach(&w);
            let got = Rc::new(RefCell::new(Vec::<String>::new()));
            {
                let g = got.clone();
                w.on_act(move |id| g.borrow_mut().push(id.to_string()));
            }
            w.window().set_size(slint::LogicalSize::new(900.0, 700.0));
            w.show().expect("shown");
            regions.borrow_mut().main.sync(&rows(build, 0));
            slint::platform::update_timers_and_animations();
            let find = |w: &MainWindow| -> ElementHandle {
                let found = ElementHandle::find_by_accessible_label(w, name).next();
                found.unwrap_or_else(|| panic!("no button {name}"))
            };
            let centre = |e: &ElementHandle| {
                let p = e.absolute_position();
                let s = e.size();
                slint::LogicalPosition::new(p.x + s.width / 2.0, p.y + s.height / 2.0)
            };
            let at = centre(&find(&w));
            w.window()
                .dispatch_event(WindowEvent::PointerMoved { position: at });
            w.window().dispatch_event(WindowEvent::PointerPressed {
                position: at,
                button: PointerEventButton::Left,
            });
            for n in 1..=redraws {
                regions.borrow_mut().main.sync(&rows(build, n));
                slint::platform::update_timers_and_animations();
            }
            let at = centre(&find(&w));
            w.window()
                .dispatch_event(WindowEvent::PointerMoved { position: at });
            w.window().dispatch_event(WindowEvent::PointerReleased {
                position: at,
                button: PointerEventButton::Left,
            });
            slint::platform::update_timers_and_animations();
            let ok = !got.borrow().is_empty();
            let _ = w.hide();
            ok
        }

        #[test]
        fn nothing_changes() {
            let b: &Build = &|d, _| {
                d.row(|r| {
                    r.button("Go");
                });
            };
            assert!(click_through(b, "Go", 3));
        }

        #[test]
        fn words_beside_it_tick() {
            let b: &Build = &|d, n| {
                d.row(|r| {
                    r.muted(format!("Running for {n} s"));
                    r.fill();
                    r.button("Stop");
                });
            };
            assert!(click_through(b, "Stop", 3));
        }

        #[test]
        fn a_spinner_comes_and_goes_beside_it() {
            let b: &Build = &|d, n| {
                d.row(|r| {
                    if n % 2 == 1 {
                        r.spinner();
                    }
                    r.muted("Checking");
                    r.fill();
                    r.button("Stop");
                });
            };
            assert!(click_through(b, "Stop", 3));
        }

        #[test]
        fn a_row_below_comes_and_goes() {
            let b: &Build = &|d, n| {
                d.row(|r| {
                    r.button("Stop");
                });
                if n % 2 == 1 {
                    d.text("A check finished");
                }
                d.row(|r| r.progress(n as f32 / 4.0, 300));
            };
            assert!(click_through(b, "Stop", 3));
        }

        #[test]
        fn a_row_above_changes_kind_at_the_same_height() {
            let b: &Build = &|d, n| {
                if n % 2 == 1 {
                    d.row(|r| {
                        r.spinner();
                        r.muted("Tests");
                    });
                } else {
                    d.text("Tests");
                }
                d.row(|r| {
                    r.button("Stop");
                });
            };
            assert!(click_through(b, "Stop", 3));
        }

        #[test]
        fn the_card_around_it_redraws() {
            let b: &Build = &|d, n| {
                d.card(|d| {
                    d.heading_with(&format!("Checks · {n} of 8"), |_| {});
                    d.row(|r| {
                        r.button("Stop");
                    });
                });
            };
            assert!(click_through(b, "Stop", 3));
        }
    }
}
