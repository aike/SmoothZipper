//! 右クリックメニューから起動されたとき（--gui）のダイアログ表示。

use std::path::{Path, PathBuf};

/// 右クリックから起動されたときに出るコンソールウィンドウを閉じる。
pub fn detach_console() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
        // コンソールを共有している他プロセス（シェル）がいなければ自分専用のコンソールなので閉じる
        let mut pids = [0u32; 2];
        if GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) <= 1 {
            FreeConsole();
        }
    }
}

pub fn info(title: &str, text: &str) {
    show(title, text, false);
}

pub fn error(title: &str, text: &str) {
    show(title, text, true);
}

#[cfg(any(windows, target_os = "macos"))]
fn show(title: &str, text: &str, is_error: bool) {
    use rfd::{MessageButtons, MessageDialog, MessageLevel};
    MessageDialog::new()
        .set_title(title)
        .set_description(text)
        .set_level(if is_error { MessageLevel::Error } else { MessageLevel::Info })
        .set_buttons(MessageButtons::Ok)
        .show();
}

#[cfg(not(any(windows, target_os = "macos")))]
fn show(title: &str, text: &str, _is_error: bool) {
    eprintln!("[{title}] {text}");
}

/// フォルダ選択ダイアログを出せる OS か
pub const DIALOG_AVAILABLE: bool = cfg!(any(windows, target_os = "macos"));

/// コピー先フォルダを選ばせる。キャンセル時は None。
#[cfg(any(windows, target_os = "macos"))]
pub fn pick_folder(title: &str, start: &Path) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .set_directory(start)
        .pick_folder()
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn pick_folder(_title: &str, _start: &Path) -> Option<PathBuf> {
    None
}
