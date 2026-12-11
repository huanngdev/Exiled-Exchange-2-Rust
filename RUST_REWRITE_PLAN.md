# Kế hoạch rewrite Exiled Exchange 2 sang Rust + egui (Windows-only)

> Trạng thái: **Draft v1** · Ngày: 2026-12-11
> Phạm vi: port toàn bộ app (Electron `main/` + Vue `renderer/`) sang **một binary Rust native**, UI bằng **egui/eframe**, **chỉ hỗ trợ Windows 10/11 x64**. macOS/Linux để sau, không viết code cho chúng nhưng giữ kiến trúc đủ sạch để thêm sau.

---

## 0. TL;DR

- Một process duy nhất, không WebSocket, không HTTP server nội bộ, không proxy. Các phần nói chuyện với nhau qua channel.
- **Overlay**: một cửa sổ eframe borderless, trong suốt, luôn ở trên, phủ đúng client area của PoE2. Có hai trạng thái: *passive* (click xuyên qua) và *interactive* (nhận input). Hành vi giống `electron-overlay-window`.
- **Win32**: tự viết bằng `windows-rs`: `SetWinEventHook` để theo dõi cửa sổ game, `WH_KEYBOARD_LL`/`WH_MOUSE_LL`, `RegisterHotKey`, `SendInput`, clipboard.
- **Logic**: parser, filters, trade query, rate limiter và poe.ninja là crate Rust thuần, không phụ thuộc UI, có test.
- **Kiểm chứng**: dùng code TS hiện tại làm *oracle*. Sinh golden JSON từ TS (item text → `ParsedItem` → filters → trade query), rồi bản Rust phải ra **giống hệt**.
- **Thứ tự**: Spike overlay → data + parser → host Win32 → price-check end-to-end → các widget còn lại → polish, packaging, auto-update.
- Ước lượng cho 1 dev full-time: **~14–20 tuần** để đạt parity các tính năng chính.

---

## 1. Hiện trạng (code TS đang có)

| Phần | Dòng | Nội dung |
|---|---|---|
| `main/src` | ~2.6k | Electron main: hotkey (`uiohook-napi` + `globalShortcut`), clipboard polling, overlay (`electron-overlay-window`), game config/log watcher, proxy HTTP, WebSocket server, tray, updater, OCR (tesseract/opencv wasm) |
| `renderer/src/parser` | ~4.1k | Parse clipboard → `ParsedItem`, stat translation matching, augment/quality calc |
| `renderer/src/web` | ~25k | Vue UI. `price-check` ~14.7k (trade query, filters, pseudo stats, bulk, trends, poeprices); `overlay` ~1.7k; `settings` ~1.5k; `ui` ~1.3k; `background` ~1k (leagues, poe.ninja, trade data); phần còn lại là các widget nhỏ |
| `renderer/public/data/<lang>` | — | `items.ndjson`, `stats.ndjson`, `client_strings.js` (JS có regex literal), `app_i18n.json`, cho 9 ngôn ngữ |
| `renderer/specs` | — | Vitest cho parser, filters, trade query, prices, client-log. **Đây là tài sản quý nhất để port.** |
| `dataParser/` | Python | Sinh data từ game files. **Giữ nguyên**, chỉ thêm bước xuất JSON cho Rust (xem §6) |

### Luồng chính hiện tại
```
Hotkey (Ctrl+D) ──uiohook──▶ main: pressKeysToCopyItemText (Ctrl[+Alt]+C qua SendInput)
                             HostClipboard poll 48ms × tối đa 500ms
                             ──WS "MAIN->CLIENT::item-text"──▶ renderer
renderer: parseClipboard → createFilters → PriceCheckWindow
          → fetch qua /proxy/www.pathofexile.com/api/trade2/... (RateLimiter)
          → hiển thị; OVERLAY->MAIN::track-area → WidgetAreaTracker (mouse move/close)
```

---

## 2. Mục tiêu và ngoài phạm vi

### Mục tiêu (v1.0 Rust)
1. Parity với bản Electron cho: **price check** (rare, unique, currency, gem, bulk, trends, pseudo, augment, quality editor), **item check / map check**, **stash search**, **chat commands**, **item search**, **stopwatch**, **notepad**, **image strip**, **settings**, **client log / xp tracker** (opt-in), **library** (alpha).
2. Đọc được `config.json` của bản Electron (configVersion ≥ 35) và import 1 lần.
3. Idle CPU ≈ 0% khi overlay không hiển thị gì. RAM < 150 MB. Khởi động < 1s (không tính tải data).
4. Một file `.exe` kèm thư mục `data/`. Installer + auto-update.
5. Chạy được với PoE2 ở chế độ **Windowed / Windowed Fullscreen**. Exclusive fullscreen không hỗ trợ, giống bản hiện tại.

### Ngoài phạm vi v1
- macOS, Linux, Wayland, Steam Deck.
- Chế độ `--listen` (client trình duyệt từ xa) và `--no-overlay`: bỏ, vì không còn web UI.
- OCR `heist-gems`: là tính năng di sản từ PoE1, PoE2 không có Heist. **Bỏ**, nếu cần thì làm lại sau với `Windows.Media.Ocr`.
- Delve grid: bỏ (PoE1).
- Dịch thuật qua Crowdin/Codeberg: giữ `app_i18n.json` làm nguồn, pipeline dịch không đổi.

---

## 3. Stack và crates

> Ghi chú: version cụ thể **pin lúc bắt đầu Phase 0** theo bản stable mới nhất trên crates.io và commit `Cargo.lock`. Bên dưới chỉ ghi lựa chọn.

| Mục đích | Crate | Ghi chú |
|---|---|---|
| UI | `eframe`, `egui`, `egui_extras` (image, table), `egui_plot` (trend chart) | Backend: thử cả `glow` và `wgpu` trong spike, chọn cái nào cho transparency ổn trên Windows (xem R1) |
| Win32 | `windows` (windows-rs) | Features: `Win32_UI_WindowsAndMessaging`, `Win32_UI_Input_KeyboardAndMouse`, `Win32_UI_Accessibility` (WinEvent), `Win32_System_DataExchange` (clipboard), `Win32_Graphics_Dwm`, `Win32_UI_HiDpi`, `Win32_System_Threading` |
| Clipboard | tự viết trên `windows` (hoặc `clipboard-win`) | Cần kiểm soát thời điểm đọc/ghi chính xác, nên không dùng `arboard` |
| Async/HTTP | `tokio` (rt-multi-thread, 2 worker), `reqwest` (rustls, gzip, brotli, cookies, json) | |
| Serde | `serde`, `serde_json` | `#[serde(flatten)] extra` để giữ field lạ trong config |
| Regex | `regex` + `fancy-regex` | `client_strings` có regex JS; cái nào cần lookaround thì dùng `fancy-regex` |
| Lỗi | `thiserror` (lib crates), `anyhow` (app) | |
| Log | `tracing`, `tracing-subscriber`, `tracing-appender` | Thay `RemoteLogger`, có ring buffer để hiện trong Settings → Debug |
| Channel/sync | `crossbeam-channel`, `parking_lot`, `arc-swap` | |
| File watch | `notify` | Client.txt, poe2_production_Config.ini |
| Tray | `tray-icon` + `muda` (menu) | Phải chạy trên thread có message loop (UI thread) |
| Paths | `directories` | `%APPDATA%` |
| Update | `velopack` | Installer + delta update qua GitHub Releases |
| Single instance | named mutex (`CreateMutexW`) | |
| Hash | `fnv` hoặc tự viết fnv1a | Data index đang dùng `@sindresorhus/fnv1a` |
| Test | `insta` (snapshot JSON), `pretty_assertions`, `rstest` | |
| Bench | `criterion` | Parser phải < 1ms/item |

---

## 4. Kiến trúc

### 4.1 Cargo workspace (ở root repo, sống cạnh code TS cho tới khi đạt parity)

```
Cargo.toml                 # [workspace]
crates/
  ee2-ipc/                 # Kiểu dùng chung: HostConfig, ShortcutAction, AppEvent, UiCommand, ClientLogEvent
  ee2-data/                # Load items/stats/client_strings/i18n theo ngôn ngữ, index, lookup
  ee2-parser/              # parse_clipboard() -> ParsedItem; stat translation; calc-base, calc-q20, magic-name, advanced-mod-desc
  ee2-trade/               # filters (create-item/stat/unique/presets/pseudo), trade query builder, trade/bulk API client, RateLimiter
  ee2-prices/              # poe.ninja / api.exiledexchange2.dev: overview, xchg rates, trends, poeprices
  ee2-config/              # Config struct + defaults + migrate + import từ Electron
  ee2-clientlog/           # Parse Client.txt -> ClientLogEvent, FileWriter (session/log-item)
  ee2-win/                 # TOÀN BỘ unsafe Win32: game window tracker, hooks, hotkeys, SendInput, clipboard, overlay window styles, focus, DPI
  ee2-app/                 # binary: eframe app, widget manager, các widget, tray, updater, wiring
tools/
  golden-gen/              # script Node chạy code TS hiện tại để sinh golden fixtures (xem §8)
  data-convert/            # (Rust) convert client_strings.js -> client_strings.json
data/                      # (build output) data runtime cho từng ngôn ngữ
```

Quy tắc:
- Chỉ `ee2-win` được dùng `unsafe` và `windows`. Các crate khác `#![forbid(unsafe_code)]`.
- `ee2-parser`, `ee2-trade`, `ee2-prices`, `ee2-config`, `ee2-clientlog` **không** phụ thuộc egui, nên test được trên mọi OS và chạy được CI trên Linux.
- `ee2-win` expose trait `Platform` (game window, input, clipboard, overlay). Sau này thêm `ee2-mac`/`ee2-linux` mà không đụng logic.

### 4.2 Threads

| Thread | Việc | Giao tiếp |
|---|---|---|
| **UI** (main thread, eframe/winit) | Vẽ egui, giữ `AppState`, tray menu, áp các lệnh lên cửa sổ overlay (`ViewportCommand`) | Nhận `AppEvent` từ `crossbeam::Receiver`, mỗi frame drain hết; worker gọi `ctx.request_repaint()` để đánh thức |
| **Input** (Win32 message loop riêng) | `WH_KEYBOARD_LL`, `WH_MOUSE_LL`, `RegisterHotKey`, `SetWinEventHook` | Hook callback **chỉ** đẩy event vào channel rồi `CallNextHookEx` ngay. Không làm việc nặng, vì `LowLevelHooksTimeout` khoảng 300ms–1s sẽ khiến Windows gỡ hook |
| **Action worker** | Thực thi chuỗi phím (copy item, paste chat, stash search), poll clipboard (48ms × 500ms) | Nhận `HostAction`, trả `AppEvent::ItemText` |
| **Tokio runtime** (2 worker) | HTTP trade/ninja/leagues/update check, file watch | Trả kết quả qua `AppEvent`, hoặc qua `Promise`/oneshot mà UI poll |

### 4.3 Thay IPC bằng enum

Port `ipc/types.ts` gần như 1:1 sang `ee2-ipc`:

```rust
pub enum AppEvent {                       // worker -> UI  (thay "MAIN->CLIENT/OVERLAY::*")
    OverlayAttached { has_access: bool },
    GameWindow(GameWindowState),          // bounds, focused, minimized
    FocusChange { game: bool, overlay: bool, using_hotkey: bool },
    ItemText { target: WidgetTarget, clipboard: String, position: PhysPoint, focus_overlay: bool },
    WidgetAction { target: String },
    HideExclusiveWidget,
    GameLog(Vec<String>),
    UpdaterState(UpdateInfo),
    Http(HttpResult),                     // kết quả trade/ninja
    Log(String),
}

pub enum HostCommand {                    // UI -> host  (thay "CLIENT/OVERLAY->MAIN::*")
    UpdateHostConfig(HostConfig),
    FocusGame,
    SetInteractive(bool),
    TrackArea { hold_key: Option<Modifier>, close_threshold: f32, from: PhysPoint, area: PhysRect },
    StashSearch(String),
    PasteInChat { text: String, send: bool },
    WriteData(WriteToFile),
    ReparseLog,
    UserAction(UserAction),               // check-for-update, update-and-restart, quit
}
```

### 4.4 State trong UI

- `AppState` (UI thread sở hữu, không Mutex): `config`, `data: Arc<GameData>`, `leagues`, `prices`, `widgets: Vec<WidgetInstance>`, `overlay_mode`, `toasts`.
- Widget là trait:
  ```rust
  trait Widget {
      fn kind(&self) -> WidgetKind;                 // wmType
      fn id(&self) -> WidgetId;                     // wmId
      fn ui(&mut self, ctx: &mut WidgetCtx, ui: &mut egui::Ui);
      fn on_event(&mut self, ev: &AppEvent, ctx: &mut WidgetCtx) {}
      fn is_visible(&self) -> bool;
      fn always_show(&self) -> bool { false }
      fn settings_ui(&mut self, ui: &mut egui::Ui) {}   // tab trong Settings
  }
  ```
- Kết quả async: mỗi request trả `poll_promise::Promise<T>` (hoặc oneshot + `Option<T>`), widget poll trong `ui()`. Đơn giản và hợp với immediate mode.

---

## 5. Overlay trên Windows (phần rủi ro nhất, làm đầu tiên)

### 5.1 Hành vi cần tái tạo (từ `electron-overlay-window` + `OverlayWindow.ts` + `WidgetAreaTracker.ts`)

| Trạng thái | Cửa sổ overlay | Input | Khi nào |
|---|---|---|---|
| **Hidden** | ẩn | — | Game không phải foreground (và overlay cũng không focus), game minimized, hoặc không có widget nào cần hiện |
| **Passive** | hiện, trong suốt, **click-through** (`WS_EX_TRANSPARENT \| WS_EX_LAYERED`), `WS_EX_NOACTIVATE` | Game nhận hết | Game focus. Hiện các widget `alwaysShow` và price-check vừa mở bằng hotkey (focusOverlay=false) |
| **Interactive** | hiện, nhận chuột/phím, có nền mờ `overlayBackground` | Overlay nhận | Nhấn `overlayKey` (Shift+Space), chuột đi vào vùng widget đang track, hoặc copy-item với `focusOverlay=true` |

Chuyển trạng thái:
- `Esc`, `Ctrl+W`, hoặc `overlayKey` khi Interactive: về Passive và **trả focus cho game** (`focusTarget`).
- Click lên nền mờ (nếu `overlayBackgroundClose`): về Passive.
- `WidgetAreaTracker` (đang Passive, có widget exclusive):
  - chuột đi vào `area`, hoặc mousedown trong `area`: Interactive;
  - chuột ra xa `from` hơn `closeThreshold` mà không giữ `holdKey` (Ctrl/Alt): đóng widget (`HideExclusiveWidget`);
  - đang Interactive (do tracker) mà chuột ra khỏi `area`: về Passive và focus game.
- Game mất focus sang app khác: Hidden (trừ khi overlay đang focus). Nếu `hideOverlayOnBlur` thì ẩn kể cả widget alwaysShow.
- PoE2 chạy với quyền admin mà app không có: `OpenProcess`/hook thất bại, hiện dialog giống bản cũ.

### 5.2 Thiết kế

- **Một viewport duy nhất** (root viewport của eframe) phủ client rect của game. Widget vẽ bằng `egui::Area`/`egui::Window` bên trong, giống bản Electron (1 BrowserWindow phủ game).
- Tạo cửa sổ:
  ```rust
  ViewportBuilder::default()
      .with_decorations(false)
      .with_transparent(true)
      .with_window_level(WindowLevel::AlwaysOnTop)
      .with_taskbar(false)
      .with_mouse_passthrough(true)
      .with_visible(false)
  ```
  Sau đó lấy `HWND` từ `CreationContext` (raw-window-handle) và đưa cho `ee2-win::OverlayController` để:
  - đảm bảo `WS_EX_TOOLWINDOW | WS_EX_TOPMOST`, bật/tắt `WS_EX_NOACTIVATE` theo mode;
  - `SetWindowPos` theo bounds của game (physical px), `SWP_NOACTIVATE`;
  - nếu `ViewportCommand::MousePassthrough` của winit không đủ (ví dụ thiếu `WS_EX_NOACTIVATE`), tự set style trực tiếp.
- **Theo dõi game** (`ee2-win::GameWindowTracker`):
  - Tìm cửa sổ theo title (`config.windowTitle`, mặc định `"Path of Exile 2"`) và class `POEWindowClass`. Có thể có nhiều tiến trình, chọn cửa sổ visible gần nhất.
  - `SetWinEventHook`: `EVENT_SYSTEM_FOREGROUND`, `EVENT_OBJECT_LOCATIONCHANGE` (lọc theo hwnd game, `OBJID_WINDOW`), `EVENT_SYSTEM_MINIMIZESTART/END`, `EVENT_OBJECT_DESTROY`, `EVENT_OBJECT_NAMECHANGE` (game tạo window trước rồi mới đổi title).
  - Bounds = `GetClientRect` + `ClientToScreen` (physical pixels). Process phải **Per-Monitor DPI Aware v2** (manifest + `SetProcessDpiAwarenessContext`).
  - Khi game không tồn tại: poll `FindWindowW` mỗi 1–2 giây (rẻ), hoặc dùng hook `EVENT_OBJECT_SHOW` toàn cục.
- **Focus** (`ee2-win::focus`):
  - `activate_overlay()`: `SetForegroundWindow(overlay)`. Windows chặn focus stealing, nhưng process vừa nhận input qua LL hook thường được phép. Fallback: kỹ thuật `AttachThreadInput` (attach vào thread của foreground window), hoặc gửi một `SendInput` Alt giả trước khi gọi. Đây là cách `electron-overlay-window` làm; cần đọc source C của nó để port chính xác.
  - `focus_game()`: `SetForegroundWindow(game_hwnd)`, cùng fallback.
- **Vẽ nền**: nền trong suốt bằng `egui::Visuals { panel_fill: TRANSPARENT, window_fill: ... }`. Khi Interactive thì vẽ một rect full-screen màu `overlayBackground`.
- **Tiết kiệm CPU**: không gọi `request_repaint()` liên tục. Khi Hidden thì `ViewportCommand::Visible(false)`. eframe không vẽ khi không có event, worker chỉ wake khi có `AppEvent`. Đo bằng Task Manager: mục tiêu ~0% khi idle.
- **Font scale / DPI**: `ctx.set_zoom_factor(config.fontSize / 16.0)` nhân với `pixels_per_point` của monitor đang chứa game.

### 5.3 Spike (Phase 0): tiêu chí pass/fail

Làm một binary riêng `crates/spike-overlay`. **Pass khi tất cả các mục sau đều đạt** trên Windows 11, PoE2 ở Windowed Fullscreen, cả 100% và 150% DPI, 1 và 2 màn hình:

1. Overlay bám đúng client area của PoE2 khi di chuyển hoặc resize (windowed), độ trễ < 1 frame cảm nhận được.
2. Passive: click và gõ phím vào game bình thường, không bị mất input, game không bị mất focus.
3. Nhấn `Shift+Space`: overlay nhận chuột/phím (gõ được vào `TextEdit`). Nhấn `Esc`: game có lại focus và nhận input ngay.
4. Hotkey `Ctrl+D` khi đang hover item: gửi `Ctrl+C`, đọc được item text từ clipboard, hiện panel cạnh con trỏ ở chế độ Passive. Chuột đi vào panel thì Interactive; đi xa thì panel đóng.
5. Alt-tab ra app khác thì overlay ẩn; quay lại thì hiện lại.
6. Nền trong suốt thật sự (không đen) với backend đã chọn.
7. Idle CPU ~0%.

**Nếu fail mục 2 hoặc 3** mà không fix được trong 1 tuần: quay lại đánh giá (tự viết window bằng Win32 + `egui-wgpu`/`egui_glow` thay vì eframe, vẫn giữ egui).

---

## 6. Data pipeline

### 6.1 Hiện tại
- `items.ndjson`, `stats.ndjson`: JSON lines, đọc trực tiếp bằng serde.
- `client_strings.js`: **module JS** có regex literal (`/^Superior (.*)$/`). Rust không đọc được.
- `app_i18n.json`: chuỗi UI.
- `renderer/src/assets/make-index-files.mjs` sinh index (stat matchers, item by name) lúc build.
- Data động tải lúc chạy: `api.exiledexchange2.dev/proxy/data/item-drop.json`, `namespaceMap.json`, `overviewData.json`, `/api/trade2/data/leagues`, trade data (stats/items/static).

### 6.2 Kế hoạch
1. **Thêm output JSON cho client strings**: sửa `dataParser` (Python) để xuất thêm `client_strings.json`, trong đó regex lưu dạng `{"$regex": "^Superior (.*)$", "flags": ""}`. Nếu chưa sửa được ngay thì viết `tools/data-convert` (Node) import `.js` rồi serialize.
2. `ee2-data` chứa:
   - Struct serde cho `BaseType`, `Stat`, `StatMatcher`, `TranslationDict`, `DropEntry`, augment/catalyst groups. Port từ `assets/data/interfaces.ts`.
   - Index lúc load (thay `make-index-files.mjs`): `HashMap<(Namespace, String), Vec<BaseType>>` cho translated và ref name; stat matcher index theo cùng thuật toán (fnv1a của chuỗi chuẩn hoá). **Phải giống từng bit với bản TS**, golden test sẽ bắt lỗi.
   - Load **async** khi khởi động (thread riêng), trong lúc đó UI hiện "Loading data…". Đổi ngôn ngữ thì load lại.
3. Đóng gói: `data/<lang>/*.json[l]` cạnh exe. Có thể nén `zstd` nếu kích thước là vấn đề. Không `include_bytes!` để update data không cần rebuild.
4. Ảnh item: URL `web.poecdn.com`. Dùng `egui_extras` image loader + cache đĩa (`%LOCALAPPDATA%\ee2-rs\cache\img`), tải qua `reqwest`.
5. Font:
   - Fontin (UI PoE) có trong `renderer/src/assets/font`.
   - **CJK** (`cmn-Hant`, `ko`, `ja`): egui không có sẵn glyph. Lazy-load font hệ thống (`C:\Windows\Fonts\msjh.ttc`, `malgun.ttf`, `YuGothM.ttc`) theo ngôn ngữ, fallback Noto nếu cần đóng gói.
   - Tiếng Nga: Fontin có Cyrillic không? Kiểm tra; nếu thiếu thì fallback Segoe UI.

---

## 7. Map module TS sang Rust

### 7.1 `main/` → `ee2-win` + `ee2-app`

| TS | Rust | Ghi chú port |
|---|---|---|
| `main.ts` | `ee2-app/src/main.rs` | single-instance mutex, DPI awareness, khởi tạo threads, eframe run |
| `server.ts` (WS + HTTP) | — (bỏ) | thay bằng channel |
| `proxy.ts` | `ee2-trade::http` | `reqwest::Client` dùng chung: cookie store, UA, whitelist host như `PROXY_HOSTS`. Xử lý cookie Cloudflare `Partitioned` (xem R3) |
| `RemoteLogger.ts` | `tracing` + ring buffer | hiện trong Settings → Debug, ghi file `%APPDATA%\ee2-rs\logs` |
| `AppTray.ts` | `ee2-app::tray` | menu: Settings, Open config folder, Check update, Quit |
| `AppUpdater.ts` | `ee2-app::updater` (velopack) | states giống `UpdateInfo` |
| `shortcuts/Shortcuts.ts` | `ee2-win::hotkeys` + `ee2-app::actions` | xem §7.3 |
| `shortcuts/HostClipboard.ts` | `ee2-win::clipboard` | Port nguyên logic: xoá clipboard nếu đang là item, poll 48ms tối đa 500ms, `isPoeItem`, `restoreClipboard` sau 120ms. Bỏ các nhánh workaround Linux |
| `shortcuts/text-box.ts` | `ee2-app::actions::{type_in_chat, stash_search}` | Port y nguyên chuỗi phím, kể cả `@last` và `AUTO_CLEAR` |
| `windowing/GameWindow.ts` | `ee2-win::game_window` | §5.2 |
| `windowing/OverlayWindow.ts` | `ee2-app::overlay` + `ee2-win::overlay` | state machine §5.1 |
| `windowing/OverlayVisibility.ts` | trong `ee2-app::overlay` | |
| `windowing/WidgetAreaTracker.ts` | `ee2-app::overlay::area_tracker` | nhận mouse move từ LL hook. Toạ độ: **mọi thứ physical px** để bỏ hết phần `dipToScreen` |
| `host-files/ConfigStore.ts` | `ee2-config::store` | ghi atomic (tmp + rename), debounce, `isTemporary` |
| `host-files/GameConfig.ts` | `ee2-config::game_ini` | đọc `poe2_production_Config.ini` lấy keybind "show advanced mods" (`showModsKey`) và highlight key |
| `host-files/GameLogWatcher.ts` | `ee2-clientlog::watcher` | `notify` + đọc phần đuôi file, chỉ khi `readClientLog` |
| `host-files/FileWriter.ts` | `ee2-clientlog::writer` | |
| `host-files/file-uploads.ts` | `ee2-app` | image strip upload ảnh local, dùng `rfd` để mở file dialog |
| `vision/*` | — (bỏ v1) | |

### 7.2 `renderer/` → các crate

| TS | Rust |
|---|---|
| `parser/Parser.ts` (~1.6k dòng, ~40 hàm `parseX`) | `ee2-parser::parser`, port từng hàm và giữ **đúng thứ tự** trong mảng `parsers` |
| `parser/ParsedItem.ts`, `meta.ts` | `ee2-parser::item` (enum `ItemRarity`, `ItemCategory`, struct `ParsedItem` serde-serializable để so golden) |
| `parser/modifiers.ts`, `stat-translations.ts`, `advanced-mod-desc.ts` | `ee2-parser::{modifiers, translate, advanced}` |
| `parser/calc-base.ts`, `calc-q20.ts`, `augment-builder.ts`, `magic-name.ts` | tương ứng |
| `web/Config.ts` (843 dòng, gồm migrations 3→35) | `ee2-config` (§9) |
| `web/background/Leagues.ts`, `TradeData.ts`, `Prices.ts` | `ee2-prices::{leagues, trade_data, ninja}` |
| `web/price-check/filters/*` | `ee2-trade::filters` |
| `web/price-check/trade/pathofexile-trade.ts` (2.1k), `pathofexile-bulk.ts`, `trade-api.ts`, `bulk-api.ts`, `common.ts` | `ee2-trade::{query, bulk, api}` |
| `web/price-check/trade/RateLimiter.ts` | `ee2-trade::ratelimit`, đọc `X-Rate-Limit-*`, `X-Rate-Limit-*-State`, `Retry-After`, tạo nhiều bucket theo policy |
| `web/price-check/price-prediction/poeprices.ts` | `ee2-prices::poeprices` |
| `web/price-check/trends/*` | `ee2-prices::trends` + UI `egui_plot` |
| `web/price-check/*.vue` | `ee2-app::widgets::price_check::*` |
| `web/overlay/*.vue` | `ee2-app::{overlay, widgets::menu, widgets::image_strip}` |
| `web/settings/*.vue` | `ee2-app::widgets::settings` |
| `web/item-check`, `map-check`, `item-search`, `stash-search`, `stopwatch`, `notepad`, `leveling`, `client-log` | `ee2-app::widgets::*` |
| `web/ui/*` (component chung) | `ee2-app::ui` (button, toggle, numeric filter, hotkey input, tooltip, item icon) |
| `web/i18n.ts` (vue-i18n) | `ee2-app::i18n`: `t!("key", args)` đọc `app_i18n.json`, hỗ trợ interpolation `{name}` và plural nếu file có dùng |

### 7.3 Hotkey và input

- **Đăng ký shortcut**: dùng `RegisterHotKey` trên input thread, chỉ khi game foreground. Electron `globalShortcut` làm vậy, nên phím bị *nuốt*, game không nhận. Khi game mất focus thì `UnregisterHotKey` hết.
- **Format phím**: giữ nguyên chuỗi `"Ctrl + Shift + D"` như config cũ. Port `ipc/KeyToCode.ts` (bảng tên ↔ VK code, `mergeTwoHotkeys`, `isModKey`) sang `ee2-ipc::keys`, có test round-trip.
- **LL hooks** chỉ để:
  - `stashScroll`: Ctrl + wheel trong vùng stash (bên trái, `uiSidebarWidth` theo tỉ lệ chiều cao game) → gửi ArrowLeft/Right và *nuốt* wheel event (return 1);
  - mouse move/down cho `WidgetAreaTracker`;
  - trạng thái modifier đang giữ (`pressedModKeys`, `keepModKeys`);
  - `logKeys` debug;
  - `overlayKey` khi game focus (hoặc dùng `RegisterHotKey`).
- **Copy item** (`pressKeysToCopyItemText`):
  - `keys = merge("Ctrl + C", showModsKey) - "C" - modifiers đang giữ`;
  - `SendInput` keydown từng key → tap `C` → sau 10ms keyup ngược thứ tự;
  - đánh dấu input giả bằng `dwExtraInfo = EE2_MAGIC` để LL hook bỏ qua chính phím của mình.
- **Hotkey trong overlay** (khi Interactive): xử lý bằng egui input (`Esc`, `Ctrl+W`, `overlayKey`).
- **Settings → Hotkey input**: widget bắt tổ hợp phím từ egui events rồi chuẩn hoá sang format chuỗi.

---

## 8. Chiến lược kiểm chứng: golden test từ code TS

Đây là xương sống chất lượng. Code TS hiện tại là **spec chạy được**.

1. **Thu fixtures**: gom text item từ `renderer/specs/Parser/items.ts`, `mods.ts`, các file test khác, cộng thêm item thật copy trong game (mọi rarity, category, ngôn ngữ). Lưu thành `fixtures/items/<lang>/<name>.txt`.
2. **`tools/golden-gen`** (Node + vite-node, chạy trong `renderer/`): với mỗi fixture:
   - `parseClipboard(text)` → `golden/parsed/<name>.json`
   - `createFilters(item, defaultPriceCheckOptions)` → `golden/filters/<name>.json`
   - `createTradeRequest(filters, item, ...)` → `golden/trade-query/<name>.json`
   - `createBulkRequest(...)` nếu áp dụng → `golden/bulk-query/<name>.json`

   Chuẩn hoá output: sort key, bỏ field runtime (timestamp).
3. **Rust tests** (`ee2-parser/tests/golden.rs`, `ee2-trade/tests/golden.rs`): đọc fixture, chạy bản Rust, `assert_json_eq!` với golden. Mỗi lần upstream đổi parser thì chạy lại `golden-gen` để thấy diff.
4. Port luôn các unit test Vitest hiện có (`specs/**`) sang `#[test]`, chuyển từng file.
5. **Config**: golden cho `upgradeConfig` (đầu vào config v3…v35 → output) nếu quyết định port migrations cũ (xem §9).
6. **HTTP**: test `RateLimiter` với clock giả (`tokio::time::pause`). Test client trade bằng `wiremock` với response mẫu ghi từ API thật.
7. **UI**: không unit test UI. Dùng checklist manual QA (§12) và `egui_kittest` cho vài widget quan trọng nếu thấy cần.
8. **CI** (GitHub Actions):
   - `windows-latest`: `cargo build --release`, `cargo test --workspace`, `cargo clippy -- -D warnings`, `cargo fmt --check`;
   - `ubuntu-latest`: test các crate thuần (`--exclude ee2-win --exclude ee2-app`) cho nhanh;
   - job `golden-check`: chạy `golden-gen` rồi `git diff --exit-code`.

---

## 9. Config và tương thích

- Struct `Config` serde 1:1 với `web/Config.ts` (`rename_all = "camelCase"`). Mỗi field có `#[serde(default)]`, và có `#[serde(flatten)] extra: serde_json::Map` để không mất field lạ.
- `widgets: Vec<WidgetConfig>` với `#[serde(tag = "wmType")]` enum cho các widget đã biết, cộng variant `Unknown(serde_json::Value)` để giữ nguyên widget chưa port.
- **Đường dẫn**: bản Rust dùng `%APPDATA%\exiled-exchange-2-rs\config.json`, **tách khỏi** bản Electron để hai app không ghi đè nhau khi chạy song song lúc thử nghiệm.
- **Import lần đầu**: nếu chưa có config Rust mà có `%APPDATA%\exiled-exchange-2\apt-data\config.json`:
  - `configVersion == 35` (hoặc ≥ 35 ≤ max đã biết): import thẳng;
  - `< 35`: **không port các migration cũ**. Báo người dùng mở bản Electron một lần để nâng cấp, hoặc import best-effort bằng serde default. Quyết định: best-effort + toast cảnh báo.
- Từ nay version config của Rust tiếp tục từ 36, có hàm `migrate(v) -> v+1` riêng.
- Ghi config: debounce 500ms, ghi `config.json.tmp` rồi `rename` (atomic). Backup `config.json.bak` trước mỗi migration.

---

## 10. HTTP và tích hợp dịch vụ ngoài

| Endpoint | Dùng cho | Ghi chú |
|---|---|---|
| `{www,ru,jp,…}.pathofexile.com/api/trade2/search`, `/fetch`, `/exchange` | trade, bulk | rate limit theo header. Site theo `realm` + `preferredTradeSite` + `language`. `pathofexile.tw` và `poe.kakaogames.com` cho garena/kakao |
| `/api/trade2/data/leagues`, `/data/stats`, `/data/items`, `/data/static` | leagues, trade data | cache đĩa + TTL |
| `api.exiledexchange2.dev/proxy/data/{item-drop,namespaceMap}.json`, `/proxy/<league>/overviewData.json` | giá ninja, drop data | `UPDATE_INTERVAL_MS`/`INTEREST_SPAN_MS` port y nguyên |
| `poe.ninja` | link trend | chỉ mở trình duyệt (`ShellExecuteW`) |
| `www.poeprices.info` | price prediction rare | |
| GitHub Releases | update | velopack |

- **User-Agent**: GGG yêu cầu tool tự nhận diện. Dùng dạng `ExiledExchange2-rs/<version> (+<url repo>)`. Không nhúng email người dùng.
- **Cookies**: `reqwest` cookie store dùng chung và persist ra đĩa (để giữ `cf_clearance`/`__cf_bm` nếu có).
- **Mở trang trade trên trình duyệt**: dùng `ShellExecuteW` mở URL `…/trade2/search/poe2/<league>/<id>`.
- Mọi request có `timeout` (10s) và hủy được (drop future khi widget đóng hoặc item mới đến).

---

## 11. Lộ trình theo phase

> Ước lượng cho 1 dev full-time, đã quen Rust và egui. Mỗi phase có **Definition of Done (DoD)**.

### Phase 0: Spike overlay + setup (1.5–2 tuần) ⚠️ go/no-go
- Workspace, CI Windows, `ee2-win` tối thiểu, `spike-overlay`.
- Kiểm tra R1 (transparency), R2 (focus), R3 (Cloudflare với reqwest).
- **DoD**: 7 tiêu chí §5.3 pass, kèm video quay màn hình. `reqwest` gọi được `trade2/search` và `fetch` từ máy thật.

### Phase 1: Data + Parser (3–4 tuần)
- `client_strings.json` pipeline, `ee2-data` (load + index), `ee2-ipc::keys`.
- `tools/golden-gen` + fixtures (≥ 150 item, đủ rarity/category, ≥ 3 ngôn ngữ: en, ru, ko).
- Port `ee2-parser` toàn bộ.
- **DoD**: 100% golden `parsed/*` khớp, unit test Parser từ Vitest đã port xanh, bench < 1ms/item.

### Phase 2: Host Win32 + core app (2–3 tuần)
- Game tracker, hooks, hotkeys (RegisterHotKey), SendInput, clipboard, overlay state machine, area tracker, tray, config load/save/import, logging, single instance, DPI.
- Chat commands, stash search, stash scroll: làm luôn ở đây vì chỉ cần host.
- **DoD**: dùng app hằng ngày được cho chat commands và stash search. Copy item ra panel debug hiện `ParsedItem` JSON.

### Phase 3: Price check end-to-end (4–6 tuần), phần lớn nhất
1. `ee2-prices`: leagues, trade data, ninja overview, xchg rates.
2. `ee2-trade`: filters (item/stat/unique/presets/pseudo/augments), query builder, trade + bulk client, rate limiter. **DoD con**: golden `filters/*` và `trade-query/*` khớp 100%.
3. UI: `PriceCheckWindow`, `CheckedItem`, `FiltersBlock`, `FilterModifier` (+ tiers, elemental), `FilterBtnNumeric`, `TradeListing`/`TradeItem`/`TradeBulk`, `OnlineFilter`, `RateLimiterState`, `PriceTrend`, `RelatedItems`, `UnidentifiedResolver`, `item-editor` (Augment/Quality), `PricePrediction`, `ExtractionValue`, `TooltipItem`, `ReloadTradeData`/fallback, settings price-check.
- **DoD**: so sánh song song với bản Electron trên ≥ 50 item thật: cùng filters mặc định, cùng query, cùng kết quả. Thời gian từ hotkey đến hiện panel < 100ms (không tính network).

### Phase 4: Widget còn lại + Settings (2–3 tuần)
- Settings đầy đủ (general, hotkeys, price-check, item-check, chat, stash search, image strip, debug, about, help).
- item-check/map-check, item-search, stopwatch, notepad, image strip, widget menu, client-log + xp tracker (opt-in), library (alpha).
- i18n đủ 9 ngôn ngữ + font CJK.
- **DoD**: checklist manual QA §12 pass cho mọi widget.

### Phase 5: Packaging, update, polish (1–2 tuần)
- velopack installer, auto-update, ký code (nếu có cert), icon, manifest (DPI, `asInvoker`).
- Tips, attach notification, first-run import config, crash log (panic hook ghi file).
- Hiệu năng: đo idle CPU, RAM, cold start.
- **DoD**: release beta trên GitHub, cài đặt và update qua 2 version liên tiếp thành công.

### Phase 6 (tuỳ chọn, sau v1)
- OCR qua `Windows.Media.Ocr` (nếu cần), xoá code TS khỏi repo, macOS/Linux.

---

## 12. Checklist manual QA (chạy trước mỗi release)

- [ ] PoE2 Windowed Fullscreen 1080p/1440p/4K, DPI 100/125/150/200%, 1 và 2 màn hình (game ở màn phụ)
- [ ] PoE2 chạy quyền admin → dialog cảnh báo
- [ ] Alt-tab, minimize/restore game, đóng/mở lại game khi app đang chạy
- [ ] Price check: normal/magic/rare/unique/currency/gem/waystone/rune/soul core/tablet/relic/flask/charm, có corrupted/mirrored/fractured/sanctified
- [ ] Bulk exchange currency; online/offline filter; rate limit (spam 20 lần) → hiện trạng thái chờ, không bị ban
- [ ] Hotkey có modifier (Alt+D, Ctrl+Alt+D) + advanced mods key
- [ ] `restoreClipboard` bật/tắt
- [ ] Chat commands với `@last`, `/hideout`, gửi/không gửi
- [ ] Stash search + Ctrl+wheel stash scroll
- [ ] Settings: đổi ngôn ngữ (en → ko → ru) không restart; đổi hotkey có hiệu lực ngay
- [ ] Import config từ Electron
- [ ] Idle CPU ~0%, RAM < 150MB sau 2 giờ chơi
- [ ] Update từ version N-1 lên N

---

## 13. Rủi ro và cách giảm

| # | Rủi ro | Mức | Giảm thiểu |
|---|---|---|---|
| R1 | eframe/winit trên Windows: cửa sổ transparent bị đen/nhấp nháy với `wgpu` (DX12 thiếu alpha composite) | Cao | Spike thử `glow` (OpenGL, transparency ổn định trên Windows) và `wgpu` (Vulkan/DX12 + `CompositeAlphaMode`). Fallback: tự tạo HWND + DirectComposition |
| R2 | Focus stealing: `SetForegroundWindow` bị Windows chặn, game không nhận lại input | Cao | Port kỹ thuật của `electron-overlay-window` (đọc source C), test kỹ trong spike |
| R3 | Cloudflare/GGG chặn `reqwest` (TLS fingerprint khác Chromium; Electron đi qua `net` của Chromium) | Trung bình–Cao | Test sớm ở Phase 0. Phương án: UA và header giống trình duyệt, cookie persist, `rustls` vs `native-tls` (SChannel có fingerprint giống Edge hơn), tôn trọng rate limit. Phương án cuối: dùng WinHTTP/WebView2 làm transport |
| R4 | Anti-cheat / ToS: overlay + SendInput | Thấp | Hành vi y hệt APT/EE2 đã được chấp nhận nhiều năm: 1 hotkey = 1 hành động, không đọc memory game |
| R5 | Parser lệch chi tiết với TS → filter sai | Trung bình | Golden test bắt buộc 100% (§8) |
| R6 | Regex JS không tương thích Rust `regex` | Thấp–Trung bình | `fancy-regex` cho pattern có lookaround. Test compile mọi regex trong data lúc load |
| R7 | Upstream EE2 (Kvan7) tiếp tục thay đổi parser/data trong lúc port | Trung bình | Định kỳ merge upstream vào nhánh TS, chạy lại `golden-gen`, diff cho thấy chỗ cần port. Ghi commit upstream đã đồng bộ trong `PORT_SYNC.md` |
| R8 | UI egui khó đạt mức "đẹp" như Vue + Tailwind | Thấp | Theme riêng (màu PoE, Fontin), component chung trong `ee2-app::ui`. Chấp nhận khác về thẩm mỹ, miễn rõ ràng và dense |
| R9 | LL hook bị Windows gỡ khi thread bận | Trung bình | Callback không cấp phát, không lock lâu, chỉ `try_send` vào channel bounded |
| R10 | DPI/multi-monitor lệch toạ độ | Trung bình | Toàn bộ host dùng physical px; chỉ convert sang points ở lớp egui; test ma trận DPI |

---

## 14. Quy ước code

- Rust edition 2024, `rust-toolchain.toml` pin stable.
- `cargo clippy --workspace -- -D warnings`, `cargo fmt`. `#![forbid(unsafe_code)]` ở mọi crate trừ `ee2-win`.
- Mọi khối `unsafe` trong `ee2-win` có comment `// SAFETY:`.
- Lỗi: lib dùng `thiserror`, app dùng `anyhow`. Không `unwrap()` ngoài test và các khởi tạo chắc chắn đúng.
- Tên module và field bám tên TS gốc (`create_stat_filters`, `parse_modifiers_poe2`…) để dễ đối chiếu khi sync upstream. Mỗi file Rust port từ TS ghi `// Port of renderer/src/....ts @ <commit>` ở đầu.
- Commit nhỏ, theo phase; PR mỗi crate hoặc module.
- License: MIT như repo gốc, giữ credit Awakened PoE Trade / Kvan7.

---

## 15. Quyết định đã chốt (2026-12-11)

1. **Repo**: workspace Rust nằm **chung repo này**. Code TS giữ làm oracle cho golden test, xoá ở Phase 6.
2. **Full Rust**: mọi thứ được ship đều là Rust. Ngoại lệ duy nhất là `tools/golden-gen` (Node, dev-only), vì nó phải chạy chính code TS cũ để sinh golden; không ship. Chuyển `client_strings.js` → JSON bằng tool **Rust** (`tools/data-convert`), không dùng Node.
3. **Delve grid**: **bỏ** (Delve là của PoE1). **Image strip**: giữ (cheat sheet).
4. **Client log + XP tracker**: giữ trong v1 (opt-in như cũ), làm ở Phase 4. **Library widget**: port luôn ở Phase 4 (vẫn sau flag alpha), không để optional.
5. **OCR heist-gems**: bỏ (PoE2 không có Heist).
6. **Ký code**: chưa có certificate, release v1 **unsigned** (SmartScreen sẽ cảnh báo, ghi rõ trong README). Pipeline để sẵn bước ký, bật khi có cert.
7. **API**: dùng lại `api.exiledexchange2.dev` như bản gốc (dự án mở).
8. **Tên**: binary `ee2-rs.exe`, AppData `%APPDATA%\exiled-exchange-2-rs`, để chạy song song với bản Electron khi thử.

---

## 16. Bước tiếp theo ngay

1. Tạo workspace + `rust-toolchain.toml` + CI Windows.
2. Viết `crates/ee2-win` (game tracker + overlay controller tối thiểu) và `crates/spike-overlay`.
3. Chạy spike trên máy Windows có PoE2, ghi kết quả vào `docs-rs/spike-report.md`, rồi quyết định go/no-go.
4. Song song: viết `tools/golden-gen` và bắt đầu gom fixtures.
