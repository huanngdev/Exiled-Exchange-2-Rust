//! The spike application: overlay state machine (plan 5.1) on top of `ee2-win`.
//!
//! Threading: `ee2-win` threads push events into channels and call `ctx.request_repaint()`
//! as their wake callback. Everything is drained in [`eframe::App::logic`], which eframe also
//! runs while the window is hidden. No code here repaints continuously.

use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use ee2_ipc::keys::{Hotkey, is_mod_key};
use ee2_ipc::{Action, HostConfig, PhysPoint, PhysRect, ShortcutAction};
use ee2_win::clipboard::HostClipboard;
use ee2_win::game_window::{GameEvent, GameWindowTracker};
use ee2_win::input::{HotkeyBinding, InputEvent, InputHandle};
use ee2_win::overlay::OverlayController;
use ee2_win::{WakeFn, send_input};
use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::area_tracker::{AreaTracker, HoldKey, Outcome, TrackerAction};

/// `GameConfig.showModsKey` default.
const SHOW_MODS_KEY: &str = "Alt";
/// `closeThreshold` of the price check widget: 2.5 * fontSize(16) CSS pixels.
const CLOSE_THRESHOLD_PX: f32 = 40.0;

pub fn native_options() -> eframe::NativeOptions {
    let viewport = egui::ViewportBuilder::default()
        .with_title("ee2 spike overlay")
        .with_decorations(false)
        .with_transparent(true)
        .with_window_level(egui::WindowLevel::AlwaysOnTop)
        .with_taskbar(false)
        .with_mouse_passthrough(true)
        .with_visible(false)
        .with_inner_size([800.0, 600.0]);

    eframe::NativeOptions {
        viewport,
        #[cfg(feature = "wgpu")]
        renderer: eframe::Renderer::Wgpu,
        #[cfg(not(feature = "wgpu"))]
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Hidden,
    Passive,
    Interactive,
}

#[derive(Default)]
struct GameState {
    hwnd: Option<isize>,
    bounds: PhysRect,
    focused: bool,
    minimized: bool,
    has_access: bool,
}

impl GameState {
    fn attached(&self) -> bool {
        self.hwnd.is_some()
    }
}

struct Panel {
    text: String,
    /// Cursor position when the hotkey was pressed (physical px).
    anchor: PhysPoint,
    /// Measured rectangle after layout (physical px).
    rect: Option<PhysRect>,
}

enum WorkerEvent {
    ItemText {
        text: String,
        anchor: PhysPoint,
        focus_overlay: bool,
        elapsed: Duration,
    },
    CopyFailed(String),
}

pub struct SpikeApp {
    ctx: egui::Context,
    // Host side.
    _game_tracker: GameWindowTracker,
    game_rx: Receiver<GameEvent>,
    input: InputHandle,
    input_rx: Receiver<InputEvent>,
    worker_tx: Sender<WorkerEvent>,
    worker_rx: Receiver<WorkerEvent>,
    clipboard: Arc<HostClipboard>,
    overlay: OverlayController,
    // Config.
    host_config: HostConfig,
    // State.
    game: GameState,
    mode: Mode,
    hotkeys_registered: bool,
    panel: Option<Panel>,
    tracker: Option<AreaTracker>,
    typing_test: String,
    // Debug counters.
    last_message: String,
    held_mods: String,
    event_count: u64,
    quit_requested: bool,
}

impl SpikeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> anyhow::Result<Self> {
        let ctx = cc.egui_ctx.clone();

        // Transparent background everywhere; widgets draw their own frames.
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::TRANSPARENT;
        visuals.window_fill = egui::Color32::from_rgba_unmultiplied(20, 20, 24, 235);
        ctx.set_visuals(visuals);

        let hwnd = match cc.window_handle()?.as_raw() {
            RawWindowHandle::Win32(h) => h.hwnd.get(),
            other => anyhow::bail!("unexpected window handle {other:?}"),
        };
        let overlay = OverlayController::new(hwnd)?;

        let host_config = HostConfig::default();
        let wake = |ctx: &egui::Context| -> WakeFn {
            let ctx = ctx.clone();
            Box::new(move || ctx.request_repaint())
        };
        let (game_tracker, game_rx) =
            GameWindowTracker::spawn(host_config.window_title.clone(), Some(wake(&ctx)))?;
        let (input, input_rx) = InputHandle::spawn(Some(wake(&ctx)))?;
        let (worker_tx, worker_rx) = crossbeam_channel::unbounded();

        let clipboard = Arc::new(HostClipboard::new(
            host_config.restore_clipboard,
            Duration::from_millis(u64::from(host_config.initial_delay)),
        ));

        Ok(Self {
            ctx,
            _game_tracker: game_tracker,
            game_rx,
            input,
            input_rx,
            worker_tx,
            worker_rx,
            clipboard,
            overlay,
            host_config,
            game: GameState::default(),
            mode: Mode::Hidden,
            hotkeys_registered: false,
            panel: None,
            tracker: None,
            typing_test: String::new(),
            last_message: String::new(),
            held_mods: String::new(),
            event_count: 0,
            quit_requested: false,
        })
    }

    /// The shortcut table (what `getConfigForHost()` would produce for these two actions).
    fn shortcuts(&self) -> Vec<ShortcutAction> {
        vec![
            ShortcutAction {
                shortcut: "Ctrl + D".into(),
                keep_mod_keys: true,
                action: Action::CopyItem {
                    focus_overlay: Some(false),
                    target: "price-check".into(),
                },
            },
            ShortcutAction {
                shortcut: self.host_config.overlay_key.clone(),
                keep_mod_keys: false,
                action: Action::ToggleOverlay,
            },
        ]
    }

    // ---- state transitions ---------------------------------------------------------

    fn note(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        tracing::info!("{msg}");
        self.last_message = msg;
    }

    /// `assertOverlayActive`.
    fn assert_overlay_active(&mut self) {
        if self.mode == Mode::Interactive {
            return;
        }
        match self.overlay.activate_overlay() {
            Ok(()) => {
                self.mode = Mode::Interactive;
                self.game.focused = false;
            }
            Err(e) => self.note(format!("activate_overlay failed: {e}")),
        }
        self.ctx.request_repaint();
    }

    /// `assertGameActive`.
    fn assert_game_active(&mut self) {
        if self.mode != Mode::Interactive {
            return;
        }
        let Some(game_hwnd) = self.game.hwnd else {
            return;
        };
        if let Err(e) = self.overlay.focus_game(game_hwnd) {
            self.note(format!("focus_game failed: {e}"));
        }
        self.mode = Mode::Passive;
        self.game.focused = true;
        self.ctx.request_repaint();
    }

    fn toggle_overlay(&mut self) {
        self.stop_tracking();
        if self.mode == Mode::Interactive {
            self.assert_game_active();
        } else {
            self.assert_overlay_active();
        }
    }

    fn stop_tracking(&mut self) {
        self.tracker = None;
        self.input.set_forward_mouse_move(false);
    }

    fn close_panel(&mut self) {
        self.panel = None;
        self.stop_tracking();
        self.ctx.request_repaint();
    }

    fn apply_outcome(&mut self, outcome: Outcome) {
        match outcome.action {
            TrackerAction::None => {}
            TrackerAction::CloseWidget => self.close_panel(),
            TrackerAction::ActivateOverlay => self.assert_overlay_active(),
            TrackerAction::ActivateGame => self.assert_game_active(),
        }
        if outcome.stop {
            self.stop_tracking();
        }
    }

    // ---- event handling ------------------------------------------------------------

    fn drain_events(&mut self) {
        while let Ok(ev) = self.game_rx.try_recv() {
            self.event_count += 1;
            self.on_game_event(ev);
        }
        while let Ok(ev) = self.input_rx.try_recv() {
            self.event_count += 1;
            self.on_input_event(ev);
        }
        while let Ok(ev) = self.worker_rx.try_recv() {
            self.on_worker_event(ev);
        }
    }

    fn on_game_event(&mut self, ev: GameEvent) {
        match ev {
            GameEvent::Attached {
                hwnd,
                bounds,
                has_access,
                focused,
                minimized,
            } => {
                self.game = GameState {
                    hwnd: Some(hwnd),
                    bounds,
                    focused,
                    minimized,
                    has_access,
                };
                if !has_access {
                    self.note("PoE2 runs with administrator rights: restart this app as admin");
                } else {
                    self.note(format!("attached to game window {hwnd:#x}"));
                }
            }
            GameEvent::Detached => {
                self.game = GameState::default();
                self.panel = None;
                self.stop_tracking();
                self.mode = Mode::Hidden;
                self.note("game window gone");
            }
            GameEvent::FocusChanged(focused) => {
                self.game.focused = focused;
                // `handlePoeWindowActiveChange`: the game got focus => no longer interactive.
                if focused && self.mode == Mode::Interactive {
                    self.mode = Mode::Passive;
                    if let Err(e) = self.overlay.set_interactive(false) {
                        tracing::warn!("set_interactive(false): {e}");
                    }
                }
            }
            GameEvent::BoundsChanged(bounds) => self.game.bounds = bounds,
            GameEvent::MinimizedChanged(m) => self.game.minimized = m,
        }
    }

    fn on_input_event(&mut self, ev: InputEvent) {
        match ev {
            InputEvent::Hotkey { id } => self.on_hotkey(id),
            InputEvent::HotkeyRegistrationFailed { id, error } => {
                self.note(format!("hotkey #{id} registration failed: {error}"));
            }
            InputEvent::MouseMove { pos, mods } => {
                if let Some(t) = self.tracker {
                    let outcome =
                        t.on_mouse_move(pos, mods.ctrl, mods.alt, self.mode == Mode::Interactive);
                    self.apply_outcome(outcome);
                }
            }
            InputEvent::MouseButton {
                down: true, pos, ..
            } => {
                if let Some(t) = self.tracker {
                    self.apply_outcome(t.on_mouse_down(pos));
                }
            }
            InputEvent::MouseButton { .. } | InputEvent::Wheel { .. } => {}
            InputEvent::Key { mods, .. } => {
                self.held_mods = format!(
                    "{}{}{}",
                    if mods.ctrl { "Ctrl " } else { "" },
                    if mods.shift { "Shift " } else { "" },
                    if mods.alt { "Alt " } else { "" },
                );
            }
        }
    }

    fn on_hotkey(&mut self, id: u32) {
        let shortcuts = self.shortcuts();
        let Some(entry) = shortcuts.get(id as usize) else {
            return;
        };
        tracing::debug!("hotkey {} -> {:?}", entry.shortcut, entry.action);
        match &entry.action {
            Action::ToggleOverlay => self.toggle_overlay(),
            Action::CopyItem { focus_overlay, .. } => {
                self.start_copy_item(
                    entry.shortcut.clone(),
                    entry.keep_mod_keys,
                    focus_overlay.unwrap_or(false),
                );
            }
            _ => {}
        }
    }

    /// `register()` handler for `copy-item` in Shortcuts.ts.
    fn start_copy_item(&mut self, shortcut: String, keep_mod_keys: bool, focus_overlay: bool) {
        let anchor = ee2_win::cursor_pos().unwrap_or_default();
        let clipboard = Arc::clone(&self.clipboard);
        let tx = self.worker_tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            // The hotkey keys are still physically down; release them first.
            if let Err(e) = send_input::release_hotkey_keys(&shortcut, keep_mod_keys) {
                tracing::warn!("release_hotkey_keys: {e}");
            }
            let pressed_mods: Vec<&str> = if keep_mod_keys {
                shortcut.split(" + ").filter(|k| is_mod_key(k)).collect()
            } else {
                Vec::new()
            };
            let result = clipboard.read_item_text_after(|| {
                if let Err(e) = send_input::copy_item_text(&pressed_mods, SHOW_MODS_KEY) {
                    tracing::warn!("copy_item_text: {e}");
                }
            });
            let ev = match result {
                Ok(text) => WorkerEvent::ItemText {
                    text,
                    anchor,
                    focus_overlay,
                    elapsed: started.elapsed(),
                },
                Err(e) => WorkerEvent::CopyFailed(e.to_string()),
            };
            let _ = tx.send(ev);
            ctx.request_repaint();
        });
    }

    fn on_worker_event(&mut self, ev: WorkerEvent) {
        match ev {
            WorkerEvent::ItemText {
                text,
                anchor,
                focus_overlay,
                elapsed,
            } => {
                self.note(format!(
                    "item text read in {elapsed:?} ({} bytes)",
                    text.len()
                ));
                let ppp = f64::from(self.ctx.pixels_per_point());
                self.tracker = Some(AreaTracker {
                    hold_key: Some(HoldKey::Ctrl),
                    from: anchor,
                    area: PhysRect::default(),
                    close_threshold: f64::from(CLOSE_THRESHOLD_PX) * ppp,
                });
                self.input.set_forward_mouse_move(true);
                self.panel = Some(Panel {
                    text,
                    anchor,
                    rect: None,
                });
                if focus_overlay {
                    self.stop_tracking();
                    self.assert_overlay_active();
                }
            }
            WorkerEvent::CopyFailed(e) => self.note(format!("copy failed: {e}")),
        }
    }

    // ---- visibility / registration sync (OverlayVisibility + Shortcuts.register) ------

    fn sync(&mut self) {
        let overlay_fg = self.overlay.is_foreground();

        // Overlay lost the foreground to some other app while interactive.
        if self.mode == Mode::Interactive && !overlay_fg && !self.game.focused {
            self.mode = Mode::Passive;
            if let Err(e) = self.overlay.set_interactive(false) {
                tracing::warn!("set_interactive(false): {e}");
            }
            self.stop_tracking();
        }

        let want_visible = self.game.attached()
            && !self.game.minimized
            && (self.game.focused || self.mode == Mode::Interactive);

        if want_visible {
            if !self.overlay.is_visible() {
                self.show_overlay();
            }
            if self.mode == Mode::Hidden {
                self.mode = Mode::Passive;
            }
        } else {
            if self.overlay.is_visible() {
                self.overlay.hide();
            }
            self.mode = Mode::Hidden;
            if self.panel.take().is_some() {
                self.stop_tracking();
            }
        }

        // Hotkeys only while the game is the foreground window.
        let want_hotkeys = self.game.attached() && self.game.focused;
        if want_hotkeys != self.hotkeys_registered {
            self.hotkeys_registered = want_hotkeys;
            if want_hotkeys {
                let bindings = self
                    .shortcuts()
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| match Hotkey::parse(&s.shortcut) {
                        Ok(hotkey) => Some(HotkeyBinding {
                            id: i as u32,
                            hotkey,
                        }),
                        Err(e) => {
                            tracing::warn!("bad shortcut {:?}: {e}", s.shortcut);
                            None
                        }
                    })
                    .collect();
                self.input.register_hotkeys(bindings);
            } else {
                self.input.unregister_hotkeys();
            }
        }
    }

    fn show_overlay(&mut self) {
        if let Err(e) = self.overlay.set_bounds(self.game.bounds) {
            tracing::warn!("set_bounds: {e}");
        }
        if let Err(e) = self.overlay.show() {
            tracing::warn!("show: {e}");
        }
        self.ctx.request_repaint();
    }

    // ---- drawing ---------------------------------------------------------------------

    fn draw(&mut self, ctx: &egui::Context) {
        let ppp = ctx.pixels_per_point();

        if self.mode == Mode::Interactive {
            ctx.layer_painter(egui::LayerId::background()).rect_filled(
                ctx.content_rect(),
                0.0,
                egui::Color32::from_black_alpha(150),
            );
            let (esc, ctrl_w, toggle) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Escape),
                    i.modifiers.ctrl && i.key_pressed(egui::Key::W),
                    i.modifiers.shift && i.key_pressed(egui::Key::Space),
                )
            });
            if esc || ctrl_w || toggle {
                self.stop_tracking();
                self.assert_game_active();
            }
        }

        self.draw_debug(ctx);

        if self.mode == Mode::Interactive {
            egui::Window::new("Typing test")
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label("Type here; Esc / Ctrl+W / Shift+Space returns to the game.");
                    ui.text_edit_singleline(&mut self.typing_test);
                    if ui.button("Quit spike").clicked() {
                        self.quit_requested = true;
                    }
                });
        }

        if let Some(panel) = self.panel.as_mut() {
            let origin = self.game.bounds;
            let pos = egui::pos2(
                (panel.anchor.x - origin.x) as f32 / ppp + 16.0,
                (panel.anchor.y - origin.y) as f32 / ppp + 16.0,
            );
            let resp = egui::Window::new("Item text (price-check panel)")
                .id(egui::Id::unique("item-panel"))
                .fixed_pos(pos)
                .collapsible(false)
                .resizable(false)
                .default_width(380.0)
                .show(ctx, |ui| {
                    ui.monospace(&panel.text);
                });
            if let Some(r) = resp {
                let rect = r.response.rect;
                let phys = PhysRect {
                    x: origin.x + (rect.min.x * ppp).round() as i32,
                    y: origin.y + (rect.min.y * ppp).round() as i32,
                    width: (rect.width() * ppp).round() as i32,
                    height: (rect.height() * ppp).round() as i32,
                };
                panel.rect = Some(phys);
                if let Some(t) = self.tracker.as_mut() {
                    t.area = phys;
                }
            }
        }
    }

    fn draw_debug(&self, ctx: &egui::Context) {
        egui::Area::new(egui::Id::unique("debug"))
            .fixed_pos(egui::pos2(8.0, 8.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(egui::Color32::from_black_alpha(190))
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        let g = &self.game;
                        let b = g.bounds;
                        ui.monospace(format!("mode:       {:?}", self.mode));
                        ui.monospace(format!(
                            "game:       {} (focused={}, minimized={}, access={})",
                            g.hwnd.map_or("none".into(), |h| format!("{h:#x}")),
                            g.focused,
                            g.minimized,
                            g.has_access
                        ));
                        ui.monospace(format!(
                            "bounds:     x={} y={} {}x{} (physical px)",
                            b.x, b.y, b.width, b.height
                        ));
                        ui.monospace(format!(
                            "ppp:        {:.2}  hotkeys: {}  tracking: {}",
                            ctx.pixels_per_point(),
                            self.hotkeys_registered,
                            self.tracker.is_some()
                        ));
                        ui.monospace(format!(
                            "events:     {}  dropped: {}  mods: {}",
                            self.event_count,
                            self.input.dropped_events(),
                            self.held_mods
                        ));
                        ui.monospace(format!("last:       {}", self.last_message));
                    });
            });
    }
}

impl eframe::App for SpikeApp {
    /// Runs before every frame and also while the window is hidden (on `request_repaint`).
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events();
        self.sync();
        if self.quit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // winit may rewrite the extended style (e.g. on set_visible); cheap if unchanged.
        if let Err(e) = self.overlay.reapply_mode() {
            tracing::warn!("reapply_mode: {e}");
        }
        self.draw(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }
}
