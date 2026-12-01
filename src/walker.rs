//! .gitignore を解釈しながらディレクトリを走査し、対象ファイルを列挙する。
//!
//! 判定の優先順位（下ほど強い）:
//! 1. 走査対象内の各階層の `.gitignore`（深い階層ほど優先、同一ファイル内は後勝ち）
//! 2. `--exclude` パターン
//! 3. `--include` パターン（.gitignore / --exclude で除外されたものを強制的に含める）
//! 4. `.git` ディレクトリは常に除外
//!
//! Git と同様、除外されたディレクトリの中身は `.gitignore` の `!` では復活できない。
//! ただし `--include` が指定されている場合は、除外ディレクトリの中も探索して
//! `--include` に一致したものだけを拾う（「救出モード」）。

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};

/// 走査オプション
#[derive(Debug, Default, Clone)]
pub struct WalkOptions {
    /// 追加の除外パターン（.gitignore 書式、ルート相対）
    pub excludes: Vec<String>,
    /// 強制的に含めるパターン（.gitignore 書式、ルート相対）
    pub includes: Vec<String>,
    /// 走査から外す絶対パス（出力先 zip やコピー先が走査対象内にある場合など）
    pub skip_paths: Vec<PathBuf>,
}

/// 列挙された 1 エントリ
#[derive(Debug, Clone)]
pub struct Entry {
    /// 絶対パス
    pub path: PathBuf,
    /// ルートからの相対パス（区切りは `/`）
    pub rel: String,
    pub is_dir: bool,
}

#[derive(Debug, Default)]
pub struct WalkResult {
    /// 対象になるエントリ（ディレクトリは親が子より先に来る）
    pub entries: Vec<Entry>,
    /// 除外されたエントリ（除外ディレクトリはそのディレクトリ自体のみ記録）
    pub ignored: Vec<Entry>,
    /// 警告（読めない .gitignore、シンボリックリンクのスキップなど）
    pub warnings: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum Decision {
    /// --include に一致（除外ルールより優先して含める）
    Forced,
    Included,
    Excluded,
}

pub struct Walker {
    root: PathBuf,
    exclude: Gitignore,
    include: Gitignore,
    has_include: bool,
    skip_paths: Vec<PathBuf>,
}

impl Walker {
    pub fn new(root: &Path, opts: &WalkOptions) -> Result<Self> {
        let root = std::path::absolute(root)
            .with_context(|| format!("パスを解決できません: {}", root.display()))?;
        if !root.is_dir() {
            bail!("フォルダではありません: {}", root.display());
        }
        let exclude = build_patterns(&root, &opts.excludes).context("--exclude の指定が不正です")?;
        let include = build_patterns(&root, &opts.includes).context("--include の指定が不正です")?;
        let skip_paths = opts
            .skip_paths
            .iter()
            .filter_map(|p| std::path::absolute(p).ok())
            .collect();
        Ok(Self {
            root,
            exclude,
            include,
            has_include: !opts.includes.is_empty(),
            skip_paths,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn walk(&self) -> Result<WalkResult> {
        let mut result = WalkResult::default();
        let mut stack = Vec::new();
        self.walk_dir(&self.root, &mut stack, false, &mut result)?;
        Ok(result)
    }

    fn walk_dir(
        &self,
        dir: &Path,
        stack: &mut Vec<Gitignore>,
        rescue: bool,
        out: &mut WalkResult,
    ) -> Result<()> {
        let pushed = self.push_gitignore(dir, stack, out);

        let mut children: Vec<fs::DirEntry> = fs::read_dir(dir)
            .with_context(|| format!("フォルダを読めません: {}", dir.display()))?
            .collect::<std::io::Result<_>>()
            .with_context(|| format!("フォルダを読めません: {}", dir.display()))?;
        children.sort_by_key(|e| e.file_name());

        for child in children {
            let path = child.path();
            if self.skip_paths.iter().any(|s| s == &path) {
                continue;
            }
            let ft = child
                .file_type()
                .with_context(|| format!("種類を取得できません: {}", path.display()))?;
            let entry = Entry {
                rel: self.rel(&path),
                is_dir: ft.is_dir(),
                path,
            };
            if ft.is_symlink() {
                out.warnings
                    .push(format!("シンボリックリンクはスキップしました: {}", entry.rel));
                continue;
            }
            if entry.is_dir && child.file_name() == ".git" {
                if !rescue {
                    out.ignored.push(entry);
                }
                continue;
            }

            match self.decide(&entry.path, entry.is_dir, stack) {
                Decision::Forced => {
                    let is_dir = entry.is_dir;
                    let path = entry.path.clone();
                    out.entries.push(entry);
                    if is_dir {
                        self.walk_dir(&path, stack, false, out)?;
                    }
                }
                Decision::Included => {
                    if rescue {
                        // 祖先が除外されているので、--include に一致しない限り含めない
                        if entry.is_dir {
                            self.walk_dir(&entry.path, stack, true, out)?;
                        }
                    } else {
                        let is_dir = entry.is_dir;
                        let path = entry.path.clone();
                        out.entries.push(entry);
                        if is_dir {
                            self.walk_dir(&path, stack, false, out)?;
                        }
                    }
                }
                Decision::Excluded => {
                    let descend = entry.is_dir && self.has_include;
                    let path = entry.path.clone();
                    if !rescue {
                        out.ignored.push(entry);
                    }
                    if descend {
                        self.walk_dir(&path, stack, true, out)?;
                    }
                }
            }
        }

        if pushed {
            stack.pop();
        }
        Ok(())
    }

    fn push_gitignore(&self, dir: &Path, stack: &mut Vec<Gitignore>, out: &mut WalkResult) -> bool {
        let gi_path = dir.join(".gitignore");
        if !gi_path.is_file() {
            return false;
        }
        let mut builder = GitignoreBuilder::new(dir);
        if let Some(err) = builder.add(&gi_path) {
            out.warnings
                .push(format!("{} の一部を解釈できません: {err}", self.rel(&gi_path)));
        }
        match builder.build() {
            Ok(gi) => {
                stack.push(gi);
                true
            }
            Err(err) => {
                out.warnings
                    .push(format!("{} を読み込めません: {err}", self.rel(&gi_path)));
                false
            }
        }
    }

    fn decide(&self, path: &Path, is_dir: bool, stack: &[Gitignore]) -> Decision {
        if self.has_include && self.include.matched(path, is_dir).is_ignore() {
            return Decision::Forced;
        }
        if self.exclude.matched(path, is_dir).is_ignore() {
            return Decision::Excluded;
        }
        // 深い階層の .gitignore から順に見て、最初に一致したものを採用する
        for gi in stack.iter().rev() {
            match gi.matched(path, is_dir) {
                Match::Ignore(_) => return Decision::Excluded,
                Match::Whitelist(_) => return Decision::Included,
                Match::None => {}
            }
        }
        Decision::Included
    }

    fn rel(&self, path: &Path) -> String {
        let rel = path.strip_prefix(&self.root).unwrap_or(path);
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    }
}

fn build_patterns(root: &Path, patterns: &[String]) -> Result<Gitignore> {
    let mut builder = GitignoreBuilder::new(root);
    for p in patterns {
        builder
            .add_line(None, p)
            .with_context(|| format!("パターン `{p}`"))?;
    }
    Ok(builder.build()?)
}

/// 便利関数: ルートを指定して一度に走査する
pub fn walk(root: &Path, opts: &WalkOptions) -> Result<(PathBuf, WalkResult)> {
    let walker = Walker::new(root, opts)?;
    let result = walker.walk()?;
    Ok((walker.root().to_path_buf(), result))
}
