// Port of uIOhook.keyToggle/keyTap usage and pressKeysToCopyItemText in main/src/shortcuts/Shortcuts.ts
//! Synthetic keyboard input via `SendInput`.
//!
//! Every event carries [`crate::EE2_MAGIC`] in `dwExtraInfo` so our own low-level hooks
//! ([`crate::input`]) can tell them apart from real input.
//!
//! These functions block the calling thread for a few milliseconds (as the TS version
//! used timers); call them from the action worker thread, never from the UI thread.

use std::mem::size_of;
use std::thread::sleep;
use std::time::Duration;

use ee2_ipc::keys::{is_mod_key, key_to_code, merge_two_hotkeys};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VIRTUAL_KEY,
};

use crate::{EE2_MAGIC, Error, Result};

/// Delay between pressing `C` and releasing the modifiers in `copy_item_text`.
/// "Game was dropping the release inputs for some reason" (TS comment).
const RELEASE_DELAY: Duration = Duration::from_millis(10);

fn is_extended(vk: u16) -> bool {
    // PageUp..ArrowDown, Insert, Delete, NumpadDivide.
    matches!(vk, 33..=40 | 45 | 46 | 111)
}

fn key_input(vk: u16, up: bool) -> INPUT {
    // SAFETY: plain FFI lookup.
    let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16;
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if is_extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: EE2_MAGIC,
            },
        },
    }
}

fn send(inputs: &[INPUT]) -> Result<()> {
    // SAFETY: `inputs` is a valid slice of fully initialised INPUT structs and the size
    // argument is the size of one element, as SendInput requires.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        // Blocked by UIPI (target elevated) or another thread's input hook.
        Err(Error::Win32(windows::core::Error::from_thread()))
    }
}

/// `uIOhook.keyToggle(key, "down")`.
pub fn key_down(vk: u16) -> Result<()> {
    send(&[key_input(vk, false)])
}

/// `uIOhook.keyToggle(key, "up")`.
pub fn key_up(vk: u16) -> Result<()> {
    send(&[key_input(vk, true)])
}

/// `uIOhook.keyTap(key, modifiers)`: press modifiers, tap `vk`, release modifiers in
/// reverse order, in a single `SendInput` call.
pub fn key_tap(vk: u16, modifiers: &[u16]) -> Result<()> {
    let mut inputs: Vec<INPUT> = modifiers.iter().map(|&m| key_input(m, false)).collect();
    inputs.push(key_input(vk, false));
    inputs.push(key_input(vk, true));
    inputs.extend(modifiers.iter().rev().map(|&m| key_input(m, true)));
    send(&inputs)
}

fn name_to_vk(name: &str) -> Result<u16> {
    key_to_code(name).ok_or_else(|| Error::UnknownKey(name.to_owned()))
}

/// `pressKeysToCopyItemText(pressedModKeys, showModsKey)`.
///
/// Presses `merge("Ctrl + C", show_mods_key)` minus `C` minus the modifiers the user is
/// already holding (`pressed_mods`, only populated for `keepModKeys` hotkeys), taps `C`, then
/// releases the pressed keys in reverse order after ~10 ms. Blocks for that duration.
pub fn copy_item_text(pressed_mods: &[&str], show_mods_key: &str) -> Result<()> {
    let merged = merge_two_hotkeys("Ctrl + C", show_mods_key);
    // On non-Mac platforms keys that are already being pressed are not toggled.
    let keys: Vec<&str> = merged
        .split(" + ")
        .filter(|k| *k != "C" && !pressed_mods.contains(k))
        .collect();
    let vks = keys
        .iter()
        .map(|k| name_to_vk(k))
        .collect::<Result<Vec<_>>>()?;

    for &vk in &vks {
        key_down(vk)?;
    }
    // Finally press `C` to copy the text.
    key_tap(name_to_vk("C")?, &[])?;

    sleep(RELEASE_DELAY);
    for &vk in vks.iter().rev() {
        key_up(vk)?;
    }
    Ok(())
}

/// The first thing every hotkey handler in `Shortcuts.register()` does: release the keys
/// of the hotkey that triggered the action, because they are still physically down.
///
/// With `keep_mod_keys` only the non-modifier key is released (modifiers stay held so the
/// action can reuse them, e.g. `Ctrl + D` then `Ctrl + C`).
pub fn release_hotkey_keys(shortcut: &str, keep_mod_keys: bool) -> Result<()> {
    if keep_mod_keys {
        if let Some(key) = shortcut.split(" + ").find(|k| !is_mod_key(k)) {
            key_up(name_to_vk(key)?)?;
        }
    } else {
        let keys: Vec<&str> = shortcut.split(" + ").collect();
        for key in keys.into_iter().rev() {
            key_up(name_to_vk(key)?)?;
        }
    }
    Ok(())
}
