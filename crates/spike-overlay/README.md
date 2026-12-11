# spike-overlay (Phase 0)

Validates the overlay design of `RUST_REWRITE_PLAN.md` section 5 on real Windows hardware.
Windows 10/11 x64 only. **Nothing here has been run yet**; it was only type-checked and linted
for `x86_64-pc-windows-msvc` from macOS.

## Build and run (on Windows)

```powershell
# glow (OpenGL) renderer, default
cargo run -p spike-overlay --release

# wgpu renderer
cargo run -p spike-overlay --release --no-default-features --features wgpu

# more logging
$env:RUST_LOG = "debug"; cargo run -p spike-overlay --release
```

Start PoE2 in Windowed or Windowed Fullscreen first (or after: the tracker polls every 1.5 s).
The overlay shows a debug box (mode, game bounds, focus, ppp, hotkeys state, event counters) at the
top-left of the game's client area.

Keys while the game is focused:

| Key | Action |
|---|---|
| `Shift + Space` | toggle Passive/Interactive (Interactive: dim background + typing test window) |
| `Esc`, `Ctrl+W`, `Shift+Space` | (Interactive) back to Passive and focus the game |
| `Ctrl + D` | copy item under the cursor, show its raw text in a panel near the cursor |

The panel uses the real `WidgetAreaTracker` rules: with `Ctrl` still held the cursor may enter the
panel (-> Interactive); moving more than 40 px away without holding `Ctrl` closes it; a click
inside the panel also makes it Interactive.

## Pass criteria (plan 5.3): fill in per configuration

Test on Windows 11, PoE2 Windowed Fullscreen, at 100% and 150% DPI, 1 and 2 monitors, for both
renderers. Mark `P` (pass), `F` (fail) and add notes.

| # | Criterion | glow 100% | glow 150% | wgpu 100% | wgpu 150% | Notes |
|---|---|---|---|---|---|---|
| 1 | Overlay follows the game client area on move/resize (windowed), lag < 1 perceptible frame | | | | | |
| 2 | Passive: clicking and typing in the game works, no lost input, game keeps focus | | | | | |
| 3 | `Shift+Space` -> overlay receives mouse/keys (typing in the TextEdit works); `Esc` -> game has focus and input immediately | | | | | |
| 4 | `Ctrl+D` over an item: item text read, panel next to the cursor in Passive; cursor into panel -> Interactive; far away -> panel closes | | | | | |
| 5 | Alt-Tab to another app hides the overlay; coming back shows it again | | | | | |
| 6 | Background is truly transparent (not black) with the renderer | | | | | |
| 7 | Idle CPU ~ 0 % (Task Manager, overlay visible but nothing happening) | | | | | |

Things worth watching specifically:

* **R1 transparency**: black or flickering background with `wgpu` (DX12 alpha mode) vs `glow`.
* **R2 focus**: after `Esc`, does the game accept keyboard input without a click? The log line
  `SetForegroundWindow blocked, falling back to synthetic Alt` (target `ee2_win::overlay`) tells
  which focus-stealing fallback was needed.
* **winit vs our window styles**: if the overlay stops being click-through or becomes
  invisible after show/hide, winit rewrote `WS_EX_*` and `OverlayController::reapply_mode`
  (called every frame in `ui`) is not enough; see the doc comment in `ee2-win/src/overlay.rs`.
* **Hidden-window repaint**: eframe 0.38 only runs `App::logic` (not `ui`) while hidden; all
  event handling lives in `logic`, so showing the overlay after Alt-Tab relies on that.
* **Elevated game**: the debug box prints `access=false` when PoE2 runs as administrator.
* Press the same hotkey repeatedly: `RegisterHotKey` uses `MOD_NOREPEAT`.

## Known gaps (spike scope)

* No stash scroll, no config file, no tray, no settings, no click-on-background close.
* Visibility follows plan 5.1 (hidden whenever the game is not foreground and the overlay is not
  focused), i.e. always as if `hideOverlayOnBlur` were on. `OverlayWindow.ts` only hides when that
  option is set; the flag is not modelled in the spike.
* `showModsKey` is hard-coded to `Alt` (the `GameConfig.ts` default).
