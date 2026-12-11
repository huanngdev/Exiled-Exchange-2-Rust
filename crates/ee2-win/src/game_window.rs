// Port of main/src/windowing/GameWindow.ts (+ the tracking half of electron-overlay-window)
//! Finds the Path of Exile 2 window and follows it.
//!
//! A dedicated thread owns a message loop and these WinEvent hooks:
//!
//! * global `EVENT_SYSTEM_FOREGROUND` and `EVENT_SYSTEM_MINIMIZESTART/END`
//!   (cheap, filtered to the game `hwnd` in the callback);
//! * while attached, one hook restricted to the game's process id covering
//!   `EVENT_OBJECT_DESTROY ..= EVENT_OBJECT_NAMECHANGE` (this includes
//!   `EVENT_OBJECT_LOCATIONCHANGE`). Restricting by process avoids the flood of
//!   location events (every cursor move) a global hook would receive.
//!
//! While the game is not found, a timer polls [`POLL_INTERVAL`] and tries again. The same
//! timer also acts as a safety net while attached (re-checks the window still exists and
//! re-syncs bounds). That poll replaces a global `EVENT_OBJECT_NAMECHANGE` hook, so a game
//! window that is created first and titled later is picked up within one poll interval.
//!
//! Bounds are the **client rect in physical screen pixels** (`GetClientRect` +
//! `ClientToScreen`), which requires Per-Monitor-V2 DPI awareness.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT, TRUE};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, EnumWindows,
    GetClassNameW, GetClientRect, GetForegroundWindow, GetMessageW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, KillTimer, MSG, OBJID_WINDOW,
    SetTimer, TranslateMessage, WINEVENT_OUTOFCONTEXT, WM_TIMER,
};
use windows::core::BOOL;

use crate::thread_util::{WM_EE2_WAKE, init_message_queue, post_quit, post_thread_message};
use crate::{PhysRect, RawHwnd, Result, WakeFn};

/// Window class of the PoE2 client.
pub const GAME_WINDOW_CLASS: &str = "POEWindowClass";
/// Default value of `config.windowTitle`.
pub const DEFAULT_WINDOW_TITLE: &str = "Path of Exile 2";
/// Poll period while the game window is not found.
pub const POLL_INTERVAL: Duration = Duration::from_millis(1500);

/// Events emitted by the tracker thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameEvent {
    /// The game window was found (or the tracked title changed to match it).
    Attached {
        hwnd: RawHwnd,
        /// Client rect in physical pixels.
        bounds: PhysRect,
        /// `false` if the game runs elevated and we cannot open its process
        /// (the Electron app shows an error dialog in this case).
        has_access: bool,
        focused: bool,
        minimized: bool,
    },
    /// The game window is gone (destroyed or renamed).
    Detached,
    /// The game became / stopped being the foreground window.
    FocusChanged(bool),
    BoundsChanged(PhysRect),
    MinimizedChanged(bool),
}

/// Handle to the tracker thread. Dropping it stops the thread.
pub struct GameWindowTracker {
    thread_id: u32,
    title: Arc<Mutex<String>>,
    join: Option<JoinHandle<()>>,
}

impl GameWindowTracker {
    /// Start tracking windows titled exactly `title` with class [`GAME_WINDOW_CLASS`].
    ///
    /// `wake` is invoked from the tracker thread after every event was queued, e.g.
    /// `Box::new(move || ctx.request_repaint())`.
    pub fn spawn(
        title: impl Into<String>,
        wake: Option<WakeFn>,
    ) -> Result<(Self, Receiver<GameEvent>)> {
        let title = Arc::new(Mutex::new(title.into()));
        let (tx, rx) = crossbeam_channel::unbounded();
        let (ready_tx, ready_rx) = crossbeam_channel::bounded(1);

        let thread_title = Arc::clone(&title);
        let join = std::thread::Builder::new()
            .name("ee2-game-window".into())
            .spawn(move || thread_main(thread_title, tx, wake, ready_tx))
            .map_err(crate::thread_util::start_error)?;
        let thread_id = ready_rx.recv().map_err(crate::thread_util::start_error)?;

        Ok((
            Self {
                thread_id,
                title,
                join: Some(join),
            },
            rx,
        ))
    }

    /// Change the window title to look for (`config.windowTitle`); re-evaluates immediately.
    pub fn set_title(&self, title: impl Into<String>) {
        let title = title.into();
        {
            let mut guard = self.title.lock().unwrap_or_else(|p| p.into_inner());
            if *guard == title {
                return;
            }
            *guard = title;
        }
        if let Err(e) = post_thread_message(self.thread_id, WM_EE2_WAKE) {
            tracing::warn!("could not wake game tracker: {e}");
        }
    }
}

impl Drop for GameWindowTracker {
    fn drop(&mut self) {
        post_quit(self.thread_id);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

struct Game {
    hwnd: HWND,
    bounds: PhysRect,
    focused: bool,
    minimized: bool,
    hook: HWINEVENTHOOK,
}

struct Tracker {
    tx: Sender<GameEvent>,
    wake: Option<WakeFn>,
    title: Arc<Mutex<String>>,
    game: Option<Game>,
    base_hooks: Vec<HWINEVENTHOOK>,
}

thread_local! {
    // WinEvent callbacks (WINEVENT_OUTOFCONTEXT) run on the thread that installed the
    // hook, from inside its message loop, so thread-local state is enough.
    static TRACKER: RefCell<Option<Tracker>> = const { RefCell::new(None) };
}

fn thread_main(
    title: Arc<Mutex<String>>,
    tx: Sender<GameEvent>,
    wake: Option<WakeFn>,
    ready: Sender<u32>,
) {
    let thread_id = init_message_queue();

    let mut base_hooks = Vec::new();
    for (min, max) in [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
    ] {
        // SAFETY: `win_event_proc` has the required signature and is `'static`; no module
        // handle is needed for WINEVENT_OUTOFCONTEXT; this thread pumps messages below.
        let hook = unsafe {
            SetWinEventHook(
                min,
                max,
                None,
                Some(win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.0.is_null() {
            tracing::error!("SetWinEventHook failed for events {min:#x}..={max:#x}");
        } else {
            base_hooks.push(hook);
        }
    }

    TRACKER.with(|t| {
        *t.borrow_mut() = Some(Tracker {
            tx,
            wake,
            title,
            game: None,
            base_hooks,
        });
    });
    let _ = ready.send(thread_id);

    with_tracker(Tracker::try_attach);

    // SAFETY: a thread timer (hwnd = NULL) delivers WM_TIMER to this thread's queue only.
    let timer = unsafe { SetTimer(None, 0, POLL_INTERVAL.as_millis() as u32, None) };

    let mut msg = MSG::default();
    loop {
        // SAFETY: `msg` is a valid out-pointer; NULL hwnd = all messages of this thread.
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if r.0 <= 0 {
            break; // WM_QUIT (0) or error (-1)
        }
        match msg.message {
            WM_TIMER => with_tracker(Tracker::poll),
            WM_EE2_WAKE => with_tracker(Tracker::refresh),
            _ => {
                // SAFETY: `msg` was filled by GetMessageW.
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }

    // SAFETY: `timer` was created above on this thread.
    unsafe {
        if timer != 0 {
            let _ = KillTimer(None, timer);
        }
    }
    TRACKER.with(|t| {
        if let Some(mut tracker) = t.borrow_mut().take() {
            tracker.detach_silently();
            for hook in tracker.base_hooks.drain(..) {
                // SAFETY: hook handles were returned by SetWinEventHook on this thread.
                unsafe {
                    let _ = UnhookWinEvent(hook);
                }
            }
        }
    });
}

fn with_tracker(f: impl FnOnce(&mut Tracker)) {
    TRACKER.with(|t| {
        if let Some(tracker) = t.borrow_mut().as_mut() {
            f(tracker);
        }
    });
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    with_tracker(|t| t.on_event(event, hwnd, id_object));
}

impl Tracker {
    fn emit(&self, ev: GameEvent) {
        tracing::debug!(?ev, "game window event");
        if self.tx.send(ev).is_ok()
            && let Some(wake) = &self.wake
        {
            wake();
        }
    }

    fn wanted_title(&self) -> String {
        self.title.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn on_event(&mut self, event: u32, hwnd: HWND, id_object: i32) {
        let is_window_obj = id_object == OBJID_WINDOW.0;
        if event == EVENT_SYSTEM_FOREGROUND {
            let focused = self.game.as_ref().is_some_and(|g| g.hwnd == hwnd);
            self.set_focused(focused);
            return;
        }
        let Some(game) = self.game.as_ref() else {
            return;
        };
        if game.hwnd != hwnd {
            return;
        }
        match event {
            e if e == EVENT_SYSTEM_MINIMIZESTART => self.set_minimized(true),
            e if e == EVENT_SYSTEM_MINIMIZEEND => {
                self.set_minimized(false);
                self.sync_bounds();
            }
            e if e == EVENT_OBJECT_LOCATIONCHANGE && is_window_obj => self.sync_bounds(),
            e if e == EVENT_OBJECT_DESTROY && is_window_obj => self.detach(),
            e if e == EVENT_OBJECT_NAMECHANGE
                && is_window_obj
                && window_text(hwnd) != self.wanted_title() =>
            {
                self.detach();
            }
            _ => {}
        }
    }

    fn set_focused(&mut self, focused: bool) {
        if let Some(g) = self.game.as_mut()
            && g.focused != focused
        {
            g.focused = focused;
            self.emit(GameEvent::FocusChanged(focused));
        }
    }

    fn set_minimized(&mut self, minimized: bool) {
        if let Some(g) = self.game.as_mut()
            && g.minimized != minimized
        {
            g.minimized = minimized;
            self.emit(GameEvent::MinimizedChanged(minimized));
        }
    }

    fn sync_bounds(&mut self) {
        let Some(g) = self.game.as_mut() else { return };
        if g.minimized {
            return; // client rect of an iconic window is meaningless (-32000, ...)
        }
        if let Some(bounds) = client_bounds(g.hwnd)
            && bounds != g.bounds
        {
            g.bounds = bounds;
            self.emit(GameEvent::BoundsChanged(bounds));
        }
    }

    /// Timer tick.
    fn poll(&mut self) {
        match self.game.as_ref() {
            None => self.try_attach(),
            Some(g) => {
                // SAFETY: IsWindow accepts any handle value.
                if !unsafe { IsWindow(Some(g.hwnd)) }.as_bool() {
                    self.detach();
                } else {
                    // Safety net in case a hook event was missed.
                    // SAFETY: IsIconic accepts any handle value.
                    let minimized = unsafe { IsIconic(g.hwnd) }.as_bool();
                    self.set_minimized(minimized);
                    // SAFETY: no arguments.
                    let fg = unsafe { GetForegroundWindow() };
                    let focused = self.game.as_ref().is_some_and(|g| g.hwnd == fg);
                    self.set_focused(focused);
                    self.sync_bounds();
                }
            }
        }
    }

    /// The configured title changed: re-evaluate the current attachment.
    fn refresh(&mut self) {
        if let Some(g) = self.game.as_ref() {
            if window_text(g.hwnd) == self.wanted_title() {
                return;
            }
            self.detach();
        }
        self.try_attach();
    }

    fn try_attach(&mut self) {
        if self.game.is_some() {
            return;
        }
        let Some(hwnd) = find_game_window(&self.wanted_title()) else {
            return;
        };
        let mut pid = 0u32;
        // SAFETY: `pid` is a valid out-pointer.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };

        // SAFETY: restricted to the game's process; callback and flags as for the base hooks.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_DESTROY,
                EVENT_OBJECT_NAMECHANGE,
                None,
                Some(win_event_proc),
                pid,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.0.is_null() {
            tracing::error!("SetWinEventHook for game process {pid} failed");
        }

        // SAFETY: no arguments.
        let focused = unsafe { GetForegroundWindow() } == hwnd;
        // SAFETY: IsIconic accepts any handle value.
        let minimized = unsafe { IsIconic(hwnd) }.as_bool();
        let bounds = client_bounds(hwnd).unwrap_or_default();
        let has_access = can_open_process(pid);

        self.game = Some(Game {
            hwnd,
            bounds,
            focused,
            minimized,
            hook,
        });
        self.emit(GameEvent::Attached {
            hwnd: hwnd.0 as isize,
            bounds,
            has_access,
            focused,
            minimized,
        });
    }

    fn detach(&mut self) {
        if self.detach_silently() {
            self.emit(GameEvent::Detached);
        }
    }

    fn detach_silently(&mut self) -> bool {
        match self.game.take() {
            Some(g) => {
                if !g.hook.0.is_null() {
                    // SAFETY: hook returned by SetWinEventHook on this thread.
                    unsafe {
                        let _ = UnhookWinEvent(g.hook);
                    }
                }
                true
            }
            None => false,
        }
    }
}

/// Client rect of `hwnd` in physical screen coordinates.
pub fn client_bounds(hwnd: HWND) -> Option<PhysRect> {
    let mut rect = RECT::default();
    let mut origin = POINT { x: 0, y: 0 };
    // SAFETY: both out-pointers are valid for the duration of the calls.
    unsafe {
        GetClientRect(hwnd, &mut rect).ok()?;
        if !ClientToScreen(hwnd, &mut origin).as_bool() {
            return None;
        }
    }
    Some(PhysRect {
        x: origin.x,
        y: origin.y,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    })
}

fn window_text(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: `buf` is a valid, writable slice.
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    // SAFETY: `buf` is a valid, writable slice.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}

struct EnumState<'a> {
    title: &'a str,
    found: Vec<HWND>,
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the `&mut EnumState` passed by `find_game_window`, which outlives
    // the synchronous EnumWindows call.
    let state = unsafe { &mut *(lparam.0 as *mut EnumState<'_>) };
    if class_name(hwnd) == GAME_WINDOW_CLASS && window_text(hwnd) == state.title {
        state.found.push(hwnd);
    }
    TRUE
}

/// Find the game window: class [`GAME_WINDOW_CLASS`], exact `title`. With several matches
/// (multiple game instances) the foreground one wins, then any visible one.
pub fn find_game_window(title: &str) -> Option<HWND> {
    let mut state = EnumState {
        title,
        found: Vec::new(),
    };
    // SAFETY: the pointer is only used during this call, see `enum_proc`.
    let res = unsafe {
        EnumWindows(
            Some(enum_proc),
            LPARAM(&mut state as *mut _ as *mut c_void as isize),
        )
    };
    if let Err(e) = res {
        tracing::debug!("EnumWindows failed: {e}");
    }
    // SAFETY: no arguments.
    let fg = unsafe { GetForegroundWindow() };
    state
        .found
        .iter()
        .copied()
        .find(|&h| h == fg)
        // SAFETY: IsWindowVisible accepts any handle value.
        .or_else(|| {
            state
                .found
                .iter()
                .copied()
                // SAFETY: IsWindowVisible accepts any handle value.
                .find(|&h| unsafe { IsWindowVisible(h) }.as_bool())
        })
        .or_else(|| state.found.first().copied())
}

/// Heuristic for "is the game elevated and out of our reach": try to open its process
/// with query rights. (Unverified on Windows; see the spike checklist.)
fn can_open_process(pid: u32) -> bool {
    // SAFETY: plain FFI; the returned handle is closed right away.
    unsafe {
        match OpenProcess(PROCESS_QUERY_INFORMATION, false, pid) {
            Ok(handle) => {
                let _ = CloseHandle(handle);
                true
            }
            Err(_) => false,
        }
    }
}
