use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Args, CommandFactory, Parser, Subcommand};

use smoothzipper::walker::{self, WalkOptions, WalkResult};
use smoothzipper::{archive, copy, menu, ui};

#[derive(Parser)]
#[command(
    name = "smoothzipper",
    version,
    about = ".gitignore で無視されたファイルを除いて zip / コピーするツール",
    after_help = "各コマンドの詳しい説明（引数・オプション）は `smoothzipper help <COMMAND>` で表示されます。\n例: smoothzipper help zip",
    disable_help_subcommand = true
)]
struct Cli {
    /// 結果をダイアログで表示する（右クリックメニューからの起動用）
    #[arg(long, global = true, hide = true)]
    gui: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Args, Clone, Default)]
struct Filter {
    /// 追加で除外するパターン（.gitignore 書式、複数指定可）
    #[arg(short = 'x', long = "exclude", value_name = "PATTERN")]
    exclude: Vec<String>,

    /// 除外されていても含めるパターン（.gitignore 書式、複数指定可）
    #[arg(short = 'i', long = "include", value_name = "PATTERN")]
    include: Vec<String>,
}

#[derive(Subcommand)]
enum Command {
    /// フォルダを zip にする
    Zip {
        /// zip にするフォルダ
        dir: PathBuf,
        /// 出力先（省略時はフォルダの隣に <フォルダ名>.zip）
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// 出力先が既にあれば上書きする
        #[arg(short, long)]
        force: bool,
        #[command(flatten)]
        filter: Filter,
    },
    /// フォルダをコピーする
    Copy {
        /// コピー元フォルダ
        src: PathBuf,
        /// コピー先フォルダ（この名前のフォルダが作られる）。省略時はダイアログで選んだフォルダの中に <コピー元フォルダ名> で作る
        dst: Option<PathBuf>,
        /// コピー先が既にあれば上書き（マージ）する
        #[arg(short, long)]
        force: bool,
        #[command(flatten)]
        filter: Filter,
    },
    /// 対象になるファイルを一覧表示する（何も書き込まない）
    List {
        dir: PathBuf,
        /// 除外されたものも `! ` 付きで表示する
        #[arg(short = 'a', long)]
        show_ignored: bool,
        #[command(flatten)]
        filter: Filter,
    },
    /// 右クリックメニューへの登録・削除を選ぶ
    Menu,
    /// このヘルプ、または指定したコマンドの詳しい説明を表示する
    Help {
        /// 説明を表示するコマンド
        #[arg(value_name = "COMMAND")]
        command: Option<String>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if cli.gui {
        ui::detach_console();
    }
    let gui = cli.gui;
    match run(cli) {
        Ok(msg) => {
            if !msg.is_empty() {
                if gui {
                    ui::info("SmoothZipper", &msg);
                } else {
                    eprintln!("{msg}");
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            let msg = format!("{e:#}");
            if gui {
                ui::error("SmoothZipper - エラー", &msg);
            } else {
                eprintln!("エラー: {msg}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<String> {
    let gui = cli.gui;
    match cli.command {
        Command::Zip { dir, output, force, filter } => cmd_zip(&dir, output, force, &filter, gui),
        Command::Copy { src, dst, force, filter } => cmd_copy(&src, dst, force, &filter, gui),
        Command::List { dir, show_ignored, filter } => cmd_list(&dir, show_ignored, &filter),
        Command::Menu => cmd_menu(),
        Command::Help { command } => cmd_help(command.as_deref()),
    }
}

/// `help [COMMAND]`: 全体または指定コマンドのヘルプを表示する
fn cmd_help(name: Option<&str>) -> Result<String> {
    let mut cmd = Cli::command();
    // --help と同じく、実際に起動された実行ファイル名を Usage に出す
    if let Some(bin) = std::env::args_os()
        .next()
        .and_then(|a| Path::new(&a).file_name().map(|n| n.to_string_lossy().into_owned()))
    {
        cmd = cmd.bin_name(bin);
    }
    cmd.build();
    match name {
        None => cmd.print_help()?,
        Some(n) => match cmd.find_subcommand_mut(n) {
            Some(sub) => sub.print_help()?,
            None => bail!("不明なコマンドです: {n}（smoothzipper help でコマンド一覧を表示）"),
        },
    }
    Ok(String::new())
}

/// 右クリックメニューの登録・削除を対話式で選ぶ
fn cmd_menu() -> Result<String> {
    use std::io::{BufRead, Write};

    if !menu::SUPPORTED {
        bail!("この OS では右クリックメニューの登録に対応していません");
    }
    println!("SmoothZipper 右クリックメニューの設定\n");
    match menu::status() {
        menu::Status::NotInstalled => println!("現在の状態: 未登録"),
        menu::Status::Installed { exe } => {
            println!("現在の状態: 登録済み");
            if let Some(registered) = exe {
                println!("  登録されている実行ファイル: {registered}");
                if let Ok(current) = std::env::current_exe() {
                    let current = current.display().to_string();
                    if !registered.eq_ignore_ascii_case(&current) {
                        println!("  ※ 今実行しているファイル（{current}）とは別の場所です。");
                        println!("    登録し直すと、今実行しているファイルに切り替わります。");
                    }
                }
            }
        }
    }
    println!();
    println!("  1) 右クリックメニューに登録する（登録済みなら登録し直す）");
    println!("  2) 右クリックメニューから削除する");
    println!("  q) 何もせずに終了");
    println!();

    let stdin = std::io::stdin();
    loop {
        print!("番号を入力してください [1/2/q]: ");
        std::io::stdout().flush()?;
        let mut line = String::new();
        if stdin.lock().read_line(&mut line)? == 0 {
            println!();
            return Ok("何もせずに終了しました".into()); // 入力の終わり（Ctrl+Z / Ctrl+D）
        }
        match line.trim() {
            "1" => return menu::install(),
            "2" => return menu::uninstall(),
            "q" | "Q" => return Ok("何もせずに終了しました".into()),
            _ => println!("1, 2, q のいずれかを入力してください。"),
        }
    }
}

fn cmd_zip(dir: &Path, output: Option<PathBuf>, force: bool, filter: &Filter, gui: bool) -> Result<String> {
    let src = abs(dir)?;
    let name = folder_name(&src)?;
    let out = match output {
        Some(o) => abs(&o)?,
        None => {
            let default = src.with_file_name(format!("{name}.zip"));
            if gui { unique_path(&default) } else { default }
        }
    };
    if out.is_dir() {
        bail!("出力先がフォルダです: {}", out.display());
    }
    if out.exists() && !force {
        bail!("出力先が既に存在します（上書きするには --force）: {}", out.display());
    }

    let opts = walk_options(filter, vec![out.clone(), archive::temp_path_for(&out)]);
    let (_, result) = walker::walk(&src, &opts)?;
    print_warnings(&result);
    let stats = archive::create_zip(&result.entries, &name, &out)?;
    Ok(format!(
        "zip を作成しました: {}\nファイル {} 件 / フォルダ {} 件 / {}（除外 {} 件）",
        out.display(),
        stats.files,
        stats.dirs,
        human_size(stats.bytes),
        result.ignored.len(),
    ) + &warning_note(&result, gui))
}

fn cmd_copy(src: &Path, dst: Option<PathBuf>, force: bool, filter: &Filter, gui: bool) -> Result<String> {
    let src = abs(src)?;
    let name = folder_name(&src)?;
    let dst = match dst {
        Some(d) => abs(&d)?,
        None if ui::DIALOG_AVAILABLE => {
            let start = src.parent().unwrap_or(&src);
            let Some(parent) = ui::pick_folder("コピー先のフォルダを選択", start) else {
                // キャンセル（右クリック起動時は何も表示しない）
                return Ok(if gui { String::new() } else { "キャンセルしました".into() });
            };
            unique_path(&parent.join(&name))
        }
        None => bail!("この環境ではフォルダ選択ダイアログを使えません。コピー先を指定してください: smoothzipper copy <SRC> <DST>"),
    };
    if dst == src {
        bail!("コピー元とコピー先が同じです");
    }
    if src.starts_with(&dst) {
        bail!("コピー先がコピー元を含んでいます: {}", dst.display());
    }
    if dst.exists() && !force {
        bail!("コピー先が既に存在します（上書きするには --force）: {}", dst.display());
    }

    let opts = walk_options(filter, vec![dst.clone()]);
    let (_, result) = walker::walk(&src, &opts)?;
    print_warnings(&result);
    let stats = copy::copy_entries(&result.entries, &dst)?;
    Ok(format!(
        "コピーしました: {}\nファイル {} 件 / フォルダ {} 件 / {}（除外 {} 件）",
        dst.display(),
        stats.files,
        stats.dirs,
        human_size(stats.bytes),
        result.ignored.len(),
    ) + &warning_note(&result, gui))
}

fn cmd_list(dir: &Path, show_ignored: bool, filter: &Filter) -> Result<String> {
    let opts = walk_options(filter, vec![]);
    let (_, result) = walker::walk(dir, &opts)?;
    print_warnings(&result);

    let mut lines: Vec<(String, bool)> = result
        .entries
        .iter()
        .map(|e| (display_rel(&e.rel, e.is_dir), false))
        .collect();
    if show_ignored {
        lines.extend(result.ignored.iter().map(|e| (display_rel(&e.rel, e.is_dir), true)));
        lines.sort();
    }
    for (rel, ignored) in &lines {
        if *ignored {
            println!("! {rel}");
        } else {
            println!("{rel}");
        }
    }
    let files = result.entries.iter().filter(|e| !e.is_dir).count();
    Ok(format!("対象: ファイル {files} 件 / 除外: {} 件", result.ignored.len()))
}

fn walk_options(filter: &Filter, skip_paths: Vec<PathBuf>) -> WalkOptions {
    WalkOptions {
        excludes: filter.exclude.clone(),
        includes: filter.include.clone(),
        skip_paths,
    }
}

fn abs(p: &Path) -> Result<PathBuf> {
    std::path::absolute(p).with_context(|| format!("パスを解決できません: {}", p.display()))
}

fn folder_name(src: &Path) -> Result<String> {
    if !src.is_dir() {
        bail!("フォルダが見つかりません: {}", src.display());
    }
    match src.file_name() {
        Some(n) => Ok(n.to_string_lossy().into_owned()),
        None => bail!("ドライブやルートフォルダ自体は対象にできません: {}", src.display()),
    }
}

/// `path` が既にあれば `name (2).ext`, `name (3).ext` ... と空いている名前を返す
fn unique_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy()));
    // フォルダ名に "." が含まれる場合に拡張子扱いしないよう、ディレクトリなら全体を stem にする
    let (stem, ext) = if path.is_dir() {
        (path.file_name().unwrap_or_default().to_string_lossy().into_owned(), String::new())
    } else {
        (stem, ext.unwrap_or_default())
    };
    (2..)
        .map(|n| path.with_file_name(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .expect("unbounded range")
}

fn display_rel(rel: &str, is_dir: bool) -> String {
    if is_dir { format!("{rel}/") } else { rel.to_string() }
}

fn print_warnings(result: &WalkResult) {
    for w in &result.warnings {
        eprintln!("警告: {w}");
    }
}

fn warning_note(result: &WalkResult, gui: bool) -> String {
    if !gui || result.warnings.is_empty() {
        return String::new();
    }
    let mut s = format!("\n\n警告 {} 件:", result.warnings.len());
    for w in result.warnings.iter().take(10) {
        s.push_str("\n・");
        s.push_str(w);
    }
    if result.warnings.len() > 10 {
        s.push_str("\n…");
    }
    s
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{bytes} B") } else { format!("{v:.1} {}", UNITS[i]) }
}

