//! 走査結果を zip に書き出す。

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::Path;
use std::time::SystemTime;

use anyhow::{Context, Result};
use chrono::{Datelike, Local, Timelike};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::walker::Entry;

#[derive(Debug, Default)]
pub struct ZipStats {
    pub files: usize,
    pub dirs: usize,
    pub bytes: u64,
}

/// `entries` を `out` に zip として書き出す。
/// zip 内のパスは `<prefix>/<rel>`（prefix が空ならそのまま rel）。
/// 書き込みは一時ファイルに行い、成功したら `out` へリネームする。
pub fn create_zip(entries: &[Entry], prefix: &str, out: &Path) -> Result<ZipStats> {
    let tmp = tmp_path(out);
    let result = write_zip(entries, prefix, &tmp);
    match result {
        Ok(stats) => {
            if out.exists() {
                fs::remove_file(out)
                    .with_context(|| format!("既存ファイルを削除できません: {}", out.display()))?;
            }
            fs::rename(&tmp, out)
                .with_context(|| format!("zip を保存できません: {}", out.display()))?;
            Ok(stats)
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn write_zip(entries: &[Entry], prefix: &str, tmp: &Path) -> Result<ZipStats> {
    let file = File::create(tmp)
        .with_context(|| format!("zip を作成できません: {}", tmp.display()))?;
    let mut zip = ZipWriter::new(BufWriter::new(file));
    let mut stats = ZipStats::default();

    if !prefix.is_empty() {
        zip.add_directory(format!("{prefix}/"), base_options())?;
    }

    for entry in entries {
        let name = if prefix.is_empty() {
            entry.rel.clone()
        } else {
            format!("{prefix}/{}", entry.rel)
        };
        let meta = fs::metadata(&entry.path)
            .with_context(|| format!("情報を取得できません: {}", entry.path.display()))?;
        let mut opts = base_options();
        if let Some(dt) = meta.modified().ok().and_then(to_zip_datetime) {
            opts = opts.last_modified_time(dt);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            opts = opts.unix_permissions(meta.permissions().mode() & 0o7777);
        }

        if entry.is_dir {
            zip.add_directory(format!("{name}/"), opts)?;
            stats.dirs += 1;
        } else {
            let size = meta.len();
            opts = opts
                .compression_method(CompressionMethod::Deflated)
                .large_file(size >= u32::MAX as u64);
            zip.start_file(&name, opts)?;
            let mut src = File::open(&entry.path)
                .with_context(|| format!("ファイルを開けません: {}", entry.path.display()))?;
            io::copy(&mut src, &mut zip)
                .with_context(|| format!("ファイルを書き込めません: {}", entry.path.display()))?;
            stats.files += 1;
            stats.bytes += size;
        }
    }

    zip.finish()?.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    Ok(stats)
}

fn base_options() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
}

fn to_zip_datetime(t: SystemTime) -> Option<DateTime> {
    let local: chrono::DateTime<Local> = t.into();
    let year = u16::try_from(local.year()).ok()?;
    DateTime::from_date_and_time(
        year,
        local.month() as u8,
        local.day() as u8,
        local.hour() as u8,
        local.minute() as u8,
        local.second() as u8,
    )
    .ok()
}

fn tmp_path(out: &Path) -> std::path::PathBuf {
    let mut name = out.file_name().unwrap_or_default().to_os_string();
    name.push(".smoothzipper-tmp");
    out.with_file_name(name)
}

/// 出力 zip の一時ファイルパス（走査から除外するために公開）
pub fn temp_path_for(out: &Path) -> std::path::PathBuf {
    tmp_path(out)
}
