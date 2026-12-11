// Port of main/src/shortcuts/HostClipboard.ts
//! Unicode text clipboard access and the item-text polling logic.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::Duration;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;

use crate::{Error, Result};

pub const POLL_DELAY: Duration = Duration::from_millis(48);
pub const POLL_LIMIT: Duration = Duration::from_millis(500);

const OPEN_RETRIES: u32 = 10;
const OPEN_RETRY_DELAY: Duration = Duration::from_millis(5);

/// RAII guard: the clipboard is open (and owned by this thread) while it lives.
struct OpenClipboardGuard;

impl OpenClipboardGuard {
    fn open() -> Result<Self> {
        for attempt in 0..OPEN_RETRIES {
            // SAFETY: NULL owner window associates the clipboard with the current task.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            if attempt + 1 < OPEN_RETRIES {
                sleep(OPEN_RETRY_DELAY);
            }
        }
        Err(Error::ClipboardBusy)
    }
}

impl Drop for OpenClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: the clipboard was opened by this thread in `open`.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Read `CF_UNICODETEXT`. Returns `Ok(None)` if the clipboard holds no text.
pub fn read_text() -> Result<Option<String>> {
    let _guard = OpenClipboardGuard::open()?;
    // SAFETY: format id is a valid constant.
    if unsafe { IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT.0)) }.is_err() {
        return Ok(None);
    }
    // SAFETY: the clipboard is open (guard alive). The handle stays owned by the
    // clipboard; we only lock it, copy the data out, and unlock.
    unsafe {
        let handle = GetClipboardData(u32::from(CF_UNICODETEXT.0))?;
        let hglobal = HGLOBAL(handle.0);
        let ptr = GlobalLock(hglobal) as *const u16;
        if ptr.is_null() {
            return Err(windows::core::Error::from_thread().into());
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
        let _ = GlobalUnlock(hglobal);
        Ok(Some(text))
    }
}

/// Replace the clipboard content with `text` (`CF_UNICODETEXT`). An empty string clears
/// the clipboard.
pub fn write_text(text: &str) -> Result<()> {
    let _guard = OpenClipboardGuard::open()?;
    // SAFETY: the clipboard is open (guard alive).
    unsafe { EmptyClipboard()? };
    if text.is_empty() {
        return Ok(());
    }
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * size_of::<u16>();

    // SAFETY: standard clipboard write sequence. `mem` is a movable block of `bytes` bytes;
    // we copy exactly `wide.len()` u16s into it while locked. On success the system owns
    // the block; on failure we free it ourselves.
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes)?;
        let dst = GlobalLock(mem) as *mut u16;
        if dst.is_null() {
            let err = windows::core::Error::from_thread();
            let _ = GlobalFree(Some(mem));
            return Err(err.into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
        let _ = GlobalUnlock(mem);
        if let Err(e) = SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(mem.0))) {
            let _ = GlobalFree(Some(mem));
            return Err(e.into());
        }
    }
    Ok(())
}

/// `isPoeItem`: does the text start with the item header of any supported language?
pub fn is_poe_item(text: &str) -> bool {
    LANGUAGE_DETECTOR
        .iter()
        .any(|(first_line, uncut_gem_line)| {
            text.starts_with(first_line) || text.starts_with(uncut_gem_line)
        })
}

/// `LANGUAGE_DETECTOR`: `(firstLine, uncutSkillGemLine)` per language
/// (en, ru, fr, de, pt, es, th, ko, cmn-Hant, cmn-Hans, ja).
const LANGUAGE_DETECTOR: &[(&str, &str)] = &[
    ("Item Class: ", "Rarity: "),
    ("Класс предмета: ", "Редкость: "),
    ("Classe d'objet: ", "Rareté: "),
    ("Gegenstandsklasse: ", "Seltenheit: "),
    ("Classe do Item: ", "Raridade: "),
    ("Clase de objeto: ", "Rareza: "),
    ("ชนิดไอเทม: ", "Rarity: "),
    ("아이템 종류: ", "아이템 희귀도: "),
    ("物品種類: ", "稀有度: "),
    ("物品类别: ", "Rarity: "),
    ("アイテムクラス: ", "レアリティ: "),
];

/// Polls the clipboard for item text after the copy keys were sent.
#[derive(Debug)]
pub struct HostClipboard {
    pub restore_clipboard: bool,
    /// Delay before the first poll (`config.priceCheck.initialDelay`, default 48 ms).
    pub initial_delay: Duration,
    polling: AtomicBool,
}

impl Default for HostClipboard {
    fn default() -> Self {
        Self {
            restore_clipboard: false,
            initial_delay: POLL_DELAY,
            polling: AtomicBool::new(false),
        }
    }
}

impl HostClipboard {
    pub fn new(restore_clipboard: bool, initial_delay: Duration) -> Self {
        Self {
            restore_clipboard,
            initial_delay,
            ..Self::default()
        }
    }

    pub fn is_polling(&self) -> bool {
        self.polling.load(Ordering::Acquire)
    }

    /// `readItemText`. Blocking; run on the action worker thread, and call it right *after*
    /// (or just before) sending the copy keys.
    ///
    /// Clears the clipboard first if it already holds a PoE item (so stale text is not
    /// mistaken for the new copy), waits `initial_delay`, then polls every 48 ms, up to
    /// ~500 ms. Optionally restores the previous text afterwards.
    ///
    /// Deviation: where the TS version shares one promise between concurrent calls, a second
    /// concurrent call fails with [`Error::ClipboardAlreadyPolling`].
    pub fn read_item_text(&self) -> Result<String> {
        self.read_item_text_after(|| {})
    }

    /// Like [`read_item_text`](Self::read_item_text), but runs `trigger` after the clipboard
    /// was snapshotted/cleared and before polling starts. Use it to send the copy keys, so the
    /// clearing step cannot race with (and wipe) the freshly copied text.
    pub fn read_item_text_after(&self, trigger: impl FnOnce()) -> Result<String> {
        if self.polling.swap(true, Ordering::AcqRel) {
            return Err(Error::ClipboardAlreadyPolling);
        }
        let result = self.read_item_text_inner(trigger);
        self.polling.store(false, Ordering::Release);
        result
    }

    fn read_item_text_inner(&self, trigger: impl FnOnce()) -> Result<String> {
        let mut text_before = read_text().unwrap_or_else(|e| {
            tracing::warn!("[ClipboardPoller] reading clipboard before copy failed: {e}");
            None
        });
        if text_before.as_deref().is_some_and(is_poe_item) {
            text_before = Some(String::new());
            write_text("")?;
        }
        let restore = |text_before: &Option<String>| {
            if self.restore_clipboard
                && let Err(e) = write_text(text_before.as_deref().unwrap_or(""))
            {
                tracing::warn!("[ClipboardPoller] restoring clipboard failed: {e}");
            }
        };

        trigger();
        sleep(self.initial_delay);
        let mut elapsed = Duration::ZERO;
        loop {
            let text_after = read_text().unwrap_or(None);
            if let Some(text) = text_after.filter(|t| is_poe_item(t)) {
                restore(&text_before);
                return Ok(text);
            }
            elapsed += POLL_DELAY;
            if elapsed < POLL_LIMIT {
                sleep(POLL_DELAY);
            } else {
                restore(&text_before);
                tracing::warn!("[ClipboardPoller] No item text found.");
                return Err(Error::ClipboardTimeout);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_items_in_all_languages() {
        assert!(is_poe_item("Item Class: Body Armours\nRarity: Rare"));
        assert!(is_poe_item("Rarity: Normal\n"));
        assert!(is_poe_item("Класс предмета: Перчатки"));
        assert!(is_poe_item("아이템 희귀도: 레어"));
        assert!(is_poe_item("アイテムクラス: 手袋"));
        assert!(!is_poe_item(""));
        assert!(!is_poe_item("hello Item Class: "));
    }
}
