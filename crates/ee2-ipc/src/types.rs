// Port of ipc/types.ts
//! Serde types whose JSON shape matches the TypeScript definitions exactly, so a
//! `HostConfig` produced by the Electron UI (or stored in a config file) can be read as is.

use serde::{Deserialize, Serialize};

/// `HostConfig` (camelCase on the wire).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostConfig {
    pub shortcuts: Vec<ShortcutAction>,
    pub restore_clipboard: bool,
    pub client_log: Option<String>,
    pub game_config: Option<String>,
    pub stash_scroll: bool,
    pub overlay_key: String,
    pub log_keys: bool,
    pub window_title: String,
    pub language: String,
    pub read_client_log: bool,
    pub library_alpha: bool,
    pub library_output_path: Option<String>,
    pub initial_delay: u32,
    pub hide_overlay_on_blur: bool,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            shortcuts: Vec::new(),
            restore_clipboard: false,
            client_log: None,
            game_config: None,
            stash_scroll: true,
            overlay_key: "Shift + Space".to_owned(),
            log_keys: false,
            window_title: "Path of Exile 2".to_owned(),
            language: "en".to_owned(),
            read_client_log: false,
            library_alpha: false,
            library_output_path: None,
            initial_delay: 48,
            hide_overlay_on_blur: false,
        }
    }
}

/// `ShortcutAction`: a hotkey plus the action it triggers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutAction {
    pub shortcut: String,
    /// TS type is the literal `true`; absent otherwise.
    #[serde(default, skip_serializing_if = "is_false")]
    pub keep_mod_keys: bool,
    pub action: Action,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// The `action` union of `ShortcutAction`, discriminated by `"type"`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    CopyItem {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        focus_overlay: Option<bool>,
        target: String,
    },
    /// Only `target: "heist-gems"` exists in TS; OCR is dropped in the rewrite but
    /// the variant is kept so existing configs still deserialize.
    OcrText {
        target: String,
    },
    TriggerEvent {
        target: String,
    },
    StashSearch {
        text: String,
    },
    ToggleOverlay,
    PasteInChat {
        text: String,
        send: bool,
    },
    TestOnly,
}

/// `UpdateInfo`, discriminated by `"state"`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum UpdateInfo {
    Initial,
    CheckingForUpdate,
    UpdateAvailable {
        version: String,
        no_download_reason: Option<NoDownloadReason>,
    },
    UpdateDownloaded {
        version: String,
    },
    UpdateNotAvailable {
        checked_at: i64,
    },
    Error {
        checked_at: i64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoDownloadReason {
    NotSupported,
    DisabledByFlag,
}

/// Stub for `ClientLogEvent` (the real tagged union is ported with `ee2-clientlog`).
/// Kept as raw JSON so nothing is lost in the meantime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClientLogEvent(pub serde_json::Value);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Shape produced by `getConfigForHost()` in renderer/src/web/Config.ts with default settings.
    fn ts_default_shortcuts() -> serde_json::Value {
        json!([
            { "shortcut": "Ctrl + D", "keepModKeys": true,
              "action": { "type": "copy-item", "target": "price-check", "focusOverlay": false } },
            { "shortcut": "Ctrl + Alt + D",
              "action": { "type": "copy-item", "target": "price-check", "focusOverlay": true } },
            { "shortcut": "Shift + Space", "action": { "type": "toggle-overlay" } },
            { "shortcut": "Alt + W", "action": { "type": "copy-item", "target": "open-wiki" } },
            { "shortcut": "F5", "action": { "type": "paste-in-chat", "text": "/hideout", "send": true } },
            { "shortcut": "Ctrl + F", "action": { "type": "stash-search", "text": "foo" } },
            { "shortcut": "F9", "keepModKeys": true,
              "action": { "type": "trigger-event", "target": "stopwatch-start-stop:1" } },
            { "shortcut": "F10", "keepModKeys": true,
              "action": { "type": "ocr-text", "target": "heist-gems" } },
            { "shortcut": "Ctrl + Alt + C", "action": { "type": "test-only" } }
        ])
    }

    #[test]
    fn ts_shortcuts_deserialize_and_round_trip() {
        let value = ts_default_shortcuts();
        let parsed: Vec<ShortcutAction> = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(parsed.len(), 9);
        assert!(parsed[0].keep_mod_keys);
        assert_eq!(
            parsed[0].action,
            Action::CopyItem {
                focus_overlay: Some(false),
                target: "price-check".into()
            }
        );
        assert_eq!(parsed[2].action, Action::ToggleOverlay);
        assert_eq!(parsed[8].action, Action::TestOnly);
        // Re-serialising must give identical JSON.
        assert_eq!(serde_json::to_value(&parsed).unwrap(), value);
    }

    #[test]
    fn host_config_from_ts_json() {
        let value = json!({
            "shortcuts": ts_default_shortcuts(),
            "restoreClipboard": false,
            "clientLog": null,
            "gameConfig": "C:\\x\\poe2_production_Config.ini",
            "stashScroll": true,
            "overlayKey": "Shift + Space",
            "logKeys": false,
            "windowTitle": "Path of Exile 2",
            "language": "en",
            "readClientLog": false,
            "libraryAlpha": false,
            "libraryOutputPath": null,
            "initialDelay": 48,
            "hideOverlayOnBlur": false
        });
        let cfg: HostConfig = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(cfg.overlay_key, "Shift + Space");
        assert_eq!(cfg.initial_delay, 48);
        assert_eq!(serde_json::to_value(&cfg).unwrap(), value);
    }

    #[test]
    fn update_info_shapes() {
        let cases = [
            (json!({"state": "initial"}), UpdateInfo::Initial),
            (
                json!({"state": "checking-for-update"}),
                UpdateInfo::CheckingForUpdate,
            ),
            (
                json!({"state": "update-available", "version": "1.2.3", "noDownloadReason": null}),
                UpdateInfo::UpdateAvailable {
                    version: "1.2.3".into(),
                    no_download_reason: None,
                },
            ),
            (
                json!({"state": "update-available", "version": "1.2.3", "noDownloadReason": "disabled-by-flag"}),
                UpdateInfo::UpdateAvailable {
                    version: "1.2.3".into(),
                    no_download_reason: Some(NoDownloadReason::DisabledByFlag),
                },
            ),
            (
                json!({"state": "update-downloaded", "version": "1"}),
                UpdateInfo::UpdateDownloaded {
                    version: "1".into(),
                },
            ),
            (
                json!({"state": "update-not-available", "checkedAt": 5}),
                UpdateInfo::UpdateNotAvailable { checked_at: 5 },
            ),
            (
                json!({"state": "error", "checkedAt": 5}),
                UpdateInfo::Error { checked_at: 5 },
            ),
        ];
        for (json, expected) in cases {
            let got: UpdateInfo = serde_json::from_value(json.clone()).unwrap();
            assert_eq!(got, expected);
            assert_eq!(serde_json::to_value(&got).unwrap(), json);
        }
    }
}
