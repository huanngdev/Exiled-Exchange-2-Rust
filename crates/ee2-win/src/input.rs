// Port of the uiohook-napi / globalShortcut parts of main/src/shortcuts/Shortcuts.ts
//! A dedicated thread with a Win32 message loop that hosts
//!
//! * `WH_KEYBOARD_LL` and `WH_MOUSE_LL` hooks, and
//! * `RegisterHotKey` registrations (messages arrive as `WM_HOTKEY` in the same loop).
//!
//! Hook callbacks do the bare minimum: classify the event, `try_send` it into a bounded
//! channel, call `CallNextHookEx`. Windows silently removes low-level hooks whose callback
//! exceeds `LowLevelHooksTimeout`, so nothing here allocates unboundedly, locks or blocks.
//! Events whose `dwExtraInfo` equals [`crate::EE2_MAGIC`] were injected by [`crate::send_input`]
//! and are not forwarded (but still update the modifier state tracking).
//!
//! Hotkeys are registered/unregistered by commands sent to this thread, so the app can
//! keep them registered only while the game is the foreground window (the Electron app does
//! the same with `globalShortcut`). Registered hotkeys are swallowed by Windows.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, Sender, TrySendError};
use ee2_ipc::keys::{Hotkey, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::thread_util::{
    WM_EE2_WAKE, init_message_queue, post_quit, post_thread_message, start_error,
};
use crate::{EE2_MAGIC, PhysPoint, Result, WakeFn};

/// Capacity of the event channel. Events arriving while it is full are dropped (and counted).
pub const EVENT_CHANNEL_CAPACITY: usize = 1024;

/// Modifier keys held at the time of an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputEvent {
    /// A key changed state. `vk` is normalised: left/right modifiers are reported as the
    /// generic `VK_SHIFT`/`VK_CONTROL`/`VK_MENU`. Only modifier keys are forwarded unless
    /// [`InputHandle::set_forward_all_keys`] is on.
    Key { vk: u16, down: bool, mods: Mods },
    /// Mouse moved. Only forwarded while [`InputHandle::set_forward_mouse_move`] is on.
    MouseMove { pos: PhysPoint, mods: Mods },
    MouseButton {
        button: MouseButton,
        down: bool,
        pos: PhysPoint,
        mods: Mods,
    },
    /// Wheel rotation; `delta` is in multiples of 120 (positive = away from the user).
    /// `swallowed` tells whether the game will not see this event.
    Wheel {
        delta: i16,
        pos: PhysPoint,
        mods: Mods,
        swallowed: bool,
    },
    /// A registered hotkey was pressed; `id` is the caller-chosen binding id.
    Hotkey { id: u32 },
    /// `RegisterHotKey` failed (typically: already registered by another application).
    HotkeyRegistrationFailed { id: u32, error: String },
}

/// A hotkey to register: caller-chosen `id` plus the parsed key combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyBinding {
    pub id: u32,
    pub hotkey: Hotkey,
}

/// Flags read by the hook callbacks.
#[derive(Default)]
struct Shared {
    forward_mouse_move: AtomicBool,
    forward_all_keys: AtomicBool,
    /// TODO(stash scroll, plan 7.3): decide *inside* the hook whether a wheel event must be
    /// swallowed (Ctrl held, game focused, cursor outside the stash area) instead of having
    /// the UI flip this flag, which would add a round-trip latency. For now a simple switch.
    swallow_wheel: AtomicBool,
    dropped_events: AtomicU64,
}

enum Command {
    RegisterHotkeys(Vec<HotkeyBinding>),
    UnregisterHotkeys,
}

struct Queue(Mutex<VecDeque<Command>>);

/// Handle to the input thread. Dropping it stops the thread and removes hooks/hotkeys.
pub struct InputHandle {
    thread_id: u32,
    shared: Arc<Shared>,
    queue: Arc<Queue>,
    join: Option<JoinHandle<()>>,
}

impl InputHandle {
    /// Start the input thread. `wake` runs on the input thread whenever an event was queued.
    pub fn spawn(wake: Option<WakeFn>) -> Result<(Self, Receiver<InputEvent>)> {
        let shared = Arc::new(Shared::default());
        let queue = Arc::new(Queue(Mutex::new(VecDeque::new())));
        let (tx, rx) = crossbeam_channel::bounded(EVENT_CHANNEL_CAPACITY);
        let (ready_tx, ready_rx) = crossbeam_channel::bounded(1);

        let (s, q) = (Arc::clone(&shared), Arc::clone(&queue));
        let join = std::thread::Builder::new()
            .name("ee2-input".into())
            .spawn(move || thread_main(s, q, tx, wake, ready_tx))
            .map_err(start_error)?;
        let thread_id = ready_rx.recv().map_err(start_error)?;
        Ok((
            Self {
                thread_id,
                shared,
                queue,
                join: Some(join),
            },
            rx,
        ))
    }

    fn send(&self, cmd: Command) {
        self.queue
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_back(cmd);
        if let Err(e) = post_thread_message(self.thread_id, WM_EE2_WAKE) {
            tracing::warn!("could not wake input thread: {e}");
        }
    }

    /// Replace the set of registered hotkeys (previous ones are unregistered first).
    /// Failures are reported as [`InputEvent::HotkeyRegistrationFailed`].
    pub fn register_hotkeys(&self, bindings: Vec<HotkeyBinding>) {
        self.send(Command::RegisterHotkeys(bindings));
    }

    /// Unregister all hotkeys (game lost focus).
    pub fn unregister_hotkeys(&self) {
        self.send(Command::UnregisterHotkeys);
    }

    /// Forward `MouseMove` events (needed by the widget area tracker). Off by default so
    /// an idle overlay is not woken up by every mouse movement.
    pub fn set_forward_mouse_move(&self, on: bool) {
        self.shared.forward_mouse_move.store(on, Ordering::Relaxed);
    }

    /// Forward every key event, not only modifiers (the `logKeys` debug option).
    pub fn set_forward_all_keys(&self, on: bool) {
        self.shared.forward_all_keys.store(on, Ordering::Relaxed);
    }

    /// Swallow mouse wheel events (the game does not receive them). See the TODO on
    /// `Shared::swallow_wheel`.
    pub fn set_swallow_wheel(&self, on: bool) {
        self.shared.swallow_wheel.store(on, Ordering::Relaxed);
    }

    /// Number of events dropped because the channel was full.
    pub fn dropped_events(&self) -> u64 {
        self.shared.dropped_events.load(Ordering::Relaxed)
    }
}

impl Drop for InputHandle {
    fn drop(&mut self) {
        post_quit(self.thread_id);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

// ---------------------------------------------------------------------------------------
// Hook-thread state
// ---------------------------------------------------------------------------------------

struct HookCtx {
    shared: Arc<Shared>,
    tx: Sender<InputEvent>,
    wake: Option<WakeFn>,
}

thread_local! {
    static CTX: RefCell<Option<HookCtx>> = const { RefCell::new(None) };
    /// Bit set of held modifier keys, left/right tracked separately. See `MOD_*` below.
    static HELD: Cell<u8> = const { Cell::new(0) };
}

const L_SHIFT: u8 = 1;
const R_SHIFT: u8 = 1 << 1;
const L_CTRL: u8 = 1 << 2;
const R_CTRL: u8 = 1 << 3;
const L_ALT: u8 = 1 << 4;
const R_ALT: u8 = 1 << 5;

fn mod_bit(vk: u32) -> Option<u8> {
    Some(match vk {
        0xA0 => L_SHIFT,
        0xA1 => R_SHIFT,
        0xA2 => L_CTRL,
        0xA3 => R_CTRL,
        0xA4 => L_ALT,
        0xA5 => R_ALT,
        _ => return None,
    })
}

fn current_mods() -> Mods {
    let held = HELD.with(Cell::get);
    Mods {
        shift: held & (L_SHIFT | R_SHIFT) != 0,
        ctrl: held & (L_CTRL | R_CTRL) != 0,
        alt: held & (L_ALT | R_ALT) != 0,
    }
}

fn seed_held_mods() {
    let down = |vk: u16| -> bool {
        // SAFETY: plain FFI query.
        (unsafe { GetAsyncKeyState(i32::from(vk)) } as u16) & 0x8000 != 0
    };
    let mut held = 0;
    for (vk, bit) in [
        (0xA0, L_SHIFT),
        (0xA1, R_SHIFT),
        (0xA2, L_CTRL),
        (0xA3, R_CTRL),
        (0xA4, L_ALT),
        (0xA5, R_ALT),
    ] {
        if down(vk) {
            held |= bit;
        }
    }
    HELD.with(|h| h.set(held));
}

fn forward(ev: InputEvent) {
    CTX.with(|c| {
        if let Some(ctx) = c.borrow().as_ref() {
            match ctx.tx.try_send(ev) {
                Ok(()) => {
                    if let Some(wake) = &ctx.wake {
                        wake();
                    }
                }
                Err(TrySendError::Full(_)) => {
                    ctx.shared.dropped_events.fetch_add(1, Ordering::Relaxed);
                }
                Err(TrySendError::Disconnected(_)) => {}
            }
        }
    });
}

fn shared_flag(f: impl FnOnce(&Shared) -> bool) -> bool {
    CTX.with(|c| c.borrow().as_ref().is_some_and(|ctx| f(&ctx.shared)))
}

fn normalise_vk(vk: u32) -> u16 {
    match vk {
        0xA0 | 0xA1 => VK_SHIFT,
        0xA2 | 0xA3 => VK_CONTROL,
        0xA4 | 0xA5 => VK_MENU,
        other => other as u16,
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_KEYBOARD_LL with code >= 0, lparam points to a valid KBDLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let down = match wparam.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => Some(true),
            WM_KEYUP | WM_SYSKEYUP => Some(false),
            _ => None,
        };
        if let Some(down) = down {
            let bit = mod_bit(info.vkCode);
            if let Some(bit) = bit {
                HELD.with(|h| h.set(if down { h.get() | bit } else { h.get() & !bit }));
            }
            let ours = info.dwExtraInfo == EE2_MAGIC;
            if !ours
                && (bit.is_some() || shared_flag(|s| s.forward_all_keys.load(Ordering::Relaxed)))
            {
                forward(InputEvent::Key {
                    vk: normalise_vk(info.vkCode),
                    down,
                    mods: current_mods(),
                });
            }
        }
    }
    // SAFETY: forwarding the unchanged arguments to the next hook in the chain.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let mut swallow = false;
    if code >= 0 {
        // SAFETY: for WH_MOUSE_LL with code >= 0, lparam points to a valid MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if info.dwExtraInfo != EE2_MAGIC {
            let pos = PhysPoint {
                x: info.pt.x,
                y: info.pt.y,
            };
            let mods = current_mods();
            let button = |button, down| InputEvent::MouseButton {
                button,
                down,
                pos,
                mods,
            };
            match wparam.0 as u32 {
                WM_MOUSEMOVE => {
                    if shared_flag(|s| s.forward_mouse_move.load(Ordering::Relaxed)) {
                        forward(InputEvent::MouseMove { pos, mods });
                    }
                }
                WM_LBUTTONDOWN => forward(button(MouseButton::Left, true)),
                WM_LBUTTONUP => forward(button(MouseButton::Left, false)),
                WM_RBUTTONDOWN => forward(button(MouseButton::Right, true)),
                WM_RBUTTONUP => forward(button(MouseButton::Right, false)),
                WM_MBUTTONDOWN => forward(button(MouseButton::Middle, true)),
                WM_MBUTTONUP => forward(button(MouseButton::Middle, false)),
                WM_MOUSEWHEEL => {
                    swallow = shared_flag(|s| s.swallow_wheel.load(Ordering::Relaxed));
                    forward(InputEvent::Wheel {
                        // High word of mouseData is a signed wheel delta.
                        delta: (info.mouseData >> 16) as u16 as i16,
                        pos,
                        mods,
                        swallowed: swallow,
                    });
                }
                _ => {}
            }
        }
    }
    if swallow {
        return LRESULT(1);
    }
    // SAFETY: forwarding the unchanged arguments to the next hook in the chain.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn thread_main(
    shared: Arc<Shared>,
    queue: Arc<Queue>,
    tx: Sender<InputEvent>,
    wake: Option<WakeFn>,
    ready: Sender<u32>,
) {
    let thread_id = init_message_queue();
    seed_held_mods();
    CTX.with(|c| *c.borrow_mut() = Some(HookCtx { shared, tx, wake }));

    // SAFETY: plain FFI query for the current module handle.
    let module: Option<HINSTANCE> = unsafe { GetModuleHandleW(None) }.ok().map(Into::into);
    // SAFETY: the procs are `'static` `extern "system"` functions with the expected signature;
    // this thread runs a message loop below, as low-level hooks require.
    let kb = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0) };
    // SAFETY: as above.
    let mouse = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0) };
    let hooks: Vec<HHOOK> = [kb, mouse]
        .into_iter()
        .filter_map(|r| match r {
            Ok(h) => Some(h),
            Err(e) => {
                tracing::error!("SetWindowsHookExW failed: {e}");
                None
            }
        })
        .collect();
    let _ = ready.send(thread_id);

    let mut registered: Vec<u32> = Vec::new();
    let mut msg = MSG::default();
    loop {
        // SAFETY: `msg` is a valid out-pointer; NULL hwnd = all messages of this thread.
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if r.0 <= 0 {
            break;
        }
        match msg.message {
            WM_HOTKEY => forward(InputEvent::Hotkey {
                id: msg.wParam.0 as u32,
            }),
            WM_EE2_WAKE => {
                let cmds: Vec<Command> = queue
                    .0
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .drain(..)
                    .collect();
                for cmd in cmds {
                    match cmd {
                        Command::UnregisterHotkeys => unregister_all(&mut registered),
                        Command::RegisterHotkeys(bindings) => {
                            unregister_all(&mut registered);
                            for b in bindings {
                                register_one(b, &mut registered);
                            }
                        }
                    }
                }
            }
            _ => {
                // SAFETY: `msg` was filled by GetMessageW.
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }

    unregister_all(&mut registered);
    for hook in hooks {
        // SAFETY: handle returned by SetWindowsHookExW on this thread.
        unsafe {
            let _ = UnhookWindowsHookEx(hook);
        }
    }
    CTX.with(|c| *c.borrow_mut() = None);
}

fn unregister_all(registered: &mut Vec<u32>) {
    for id in registered.drain(..) {
        // SAFETY: id was registered on this thread with a NULL hwnd.
        if let Err(e) = unsafe { UnregisterHotKey(None, id as i32) } {
            tracing::debug!("UnregisterHotKey({id}) failed: {e}");
        }
    }
}

fn register_one(b: HotkeyBinding, registered: &mut Vec<u32>) {
    let Some(vk) = b.hotkey.vk else {
        forward(InputEvent::HotkeyRegistrationFailed {
            id: b.id,
            error: "hotkey has no non-modifier key".into(),
        });
        return;
    };
    // MOD_NOREPEAT: holding the hotkey must not retrigger the action (deviation from
    // Electron's globalShortcut, which auto-repeats).
    let mut mods = MOD_NOREPEAT;
    if b.hotkey.ctrl {
        mods |= MOD_CONTROL;
    }
    if b.hotkey.shift {
        mods |= MOD_SHIFT;
    }
    if b.hotkey.alt {
        mods |= MOD_ALT;
    }
    let _: HOT_KEY_MODIFIERS = mods;
    // SAFETY: NULL hwnd registers the hotkey for this thread; WM_HOTKEY arrives in its queue.
    match unsafe { RegisterHotKey(None, b.id as i32, mods, u32::from(vk)) } {
        Ok(()) => registered.push(b.id),
        Err(e) => forward(InputEvent::HotkeyRegistrationFailed {
            id: b.id,
            error: e.to_string(),
        }),
    }
}
