use anyhow::{Context, Result, ensure};
use slint::ComponentHandle;
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    process::Command,
};

use super::{FileKind, check_url};
use crate::AppWindow;

pub fn choose(
    owner: AppWindow,
    save: bool,
    kind: FileKind,
    suggested: &str,
) -> Result<Option<PathBuf>> {
    let (label, extensions) = kind.filter();
    let dialog = rfd::FileDialog::new()
        .set_parent(&owner.window().window_handle())
        .add_filter(label, extensions);
    Ok(if save {
        dialog.set_file_name(suggested).save_file()
    } else {
        dialog.pick_file()
    })
}

pub fn open_url(_: AppWindow, url: &str) -> Result<()> {
    check_url(url)?;
    let mut child = Command::new("xdg-open")
        .arg(url)
        .spawn()
        .context("Could not open the link in your browser")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

// Keep ownership while another process requests the X11/Wayland selection.
// Do not read clipboard contents in order to watch for clipboard changes.
thread_local! {
    static CLIPBOARD: RefCell<Option<arboard::Clipboard>> = const { RefCell::new(None) };
    static SEQUENCE: Cell<u32> = const { Cell::new(0) };
}

fn clipboard<T>(operation: impl FnOnce(&mut arboard::Clipboard) -> Result<T>) -> Result<T> {
    CLIPBOARD.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = Some(arboard::Clipboard::new().context("Clipboard unavailable")?);
        }
        operation(slot.as_mut().unwrap())
    })
}

pub fn invalidate_pending_copy() {
    SEQUENCE.set(SEQUENCE.get().wrapping_add(1));
}

pub fn clipboard_sequence() -> u32 {
    invalidate_pending_copy();
    SEQUENCE.get()
}

pub fn copy(owner: AppWindow, text: &str) -> Result<()> {
    copy_if_current(owner, text, None)
}

pub fn copy_if_current(_: AppWindow, text: &str, sequence: Option<u32>) -> Result<()> {
    ensure!(
        sequence.is_none_or(|s| s == SEQUENCE.get()),
        "Copy the crosshair code again."
    );
    invalidate_pending_copy();
    clipboard(|board| Ok(board.set_text(text)?))
}

pub fn paste(owner: AppWindow) -> Result<String> {
    paste_limited(owner, crosshair_core::MAX_CONFIG_BYTES * 2)
}

pub fn paste_limited(_: AppWindow, max_bytes: usize) -> Result<String> {
    let text = clipboard(|board| Ok(board.get_text()?))?;
    ensure!(
        text.len() <= max_bytes,
        "Clipboard text exceeds the import limit"
    );
    Ok(text)
}
