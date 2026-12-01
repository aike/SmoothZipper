//! 走査結果を別フォルダにコピーする。

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use filetime::FileTime;

use crate::walker::Entry;

#[derive(Debug, Default)]
pub struct CopyStats {
    pub files: usize,
    pub dirs: usize,
    pub bytes: u64,
}

/// `entries` を `dst` 以下にコピーする。`dst` は無ければ作成する。
pub fn copy_entries(entries: &[Entry], dst: &Path) -> Result<CopyStats> {
    fs::create_dir_all(dst).with_context(|| format!("フォルダを作成できません: {}", dst.display()))?;
    let mut stats = CopyStats::default();
    let mut dir_times = Vec::new();

    for entry in entries {
        let target = dst.join(&entry.rel);
        if entry.is_dir {
            fs::create_dir_all(&target)
                .with_context(|| format!("フォルダを作成できません: {}", target.display()))?;
            if let Ok(meta) = fs::metadata(&entry.path) {
                dir_times.push((target, FileTime::from_last_modification_time(&meta)));
            }
            stats.dirs += 1;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("フォルダを作成できません: {}", parent.display()))?;
            }
            let bytes = fs::copy(&entry.path, &target).with_context(|| {
                format!("コピーできません: {} -> {}", entry.path.display(), target.display())
            })?;
            let meta = fs::metadata(&entry.path)?;
            filetime::set_file_mtime(&target, FileTime::from_last_modification_time(&meta))
                .with_context(|| format!("更新日時を設定できません: {}", target.display()))?;
            stats.files += 1;
            stats.bytes += bytes;
        }
    }

    // ファイル書き込みでフォルダの更新日時が変わるので、最後に深い順で設定する
    for (dir, time) in dir_times.into_iter().rev() {
        let _ = filetime::set_file_mtime(&dir, time);
    }
    Ok(stats)
}
