use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use smoothzipper::walker::{WalkOptions, walk};
use tempfile::TempDir;

/// `files` を作成する。末尾が `/` のものは空フォルダ。
fn setup(files: &[(&str, &str)]) -> TempDir {
    let tmp = TempDir::new().unwrap();
    for (path, content) in files {
        let p = tmp.path().join(path);
        if path.ends_with('/') {
            fs::create_dir_all(&p).unwrap();
        } else {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, content).unwrap();
        }
    }
    tmp
}

/// 対象になるファイル（ディレクトリは除く）の相対パス集合
fn files(root: &Path, opts: &WalkOptions) -> BTreeSet<String> {
    let (_, r) = walk(root, opts).unwrap();
    r.entries.into_iter().filter(|e| !e.is_dir).map(|e| e.rel).collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn no_gitignore_includes_everything() {
    let t = setup(&[("a.txt", ""), ("sub/b.txt", ""), (".hidden", "")]);
    assert_eq!(files(t.path(), &Default::default()), set(&[".hidden", "a.txt", "sub/b.txt"]));
}

#[test]
fn basic_patterns_and_dir_pruning() {
    let t = setup(&[
        (".gitignore", "*.log\nnode_modules/\n"),
        ("app.js", ""),
        ("debug.log", ""),
        ("src/x.log", ""),
        ("node_modules/pkg/index.js", ""),
    ]);
    assert_eq!(files(t.path(), &Default::default()), set(&[".gitignore", "app.js"]));

    // 除外ディレクトリは中身ではなくディレクトリ自体が記録される
    let (_, r) = walk(t.path(), &Default::default()).unwrap();
    let ignored: BTreeSet<_> = r.ignored.iter().map(|e| e.rel.clone()).collect();
    assert_eq!(ignored, set(&["debug.log", "node_modules", "src/x.log"]));
}

#[test]
fn negation() {
    let t = setup(&[(".gitignore", "*.log\n!keep.log\n"), ("a.log", ""), ("keep.log", "")]);
    assert_eq!(files(t.path(), &Default::default()), set(&[".gitignore", "keep.log"]));
}

#[test]
fn cannot_reinclude_inside_ignored_dir() {
    // Git 仕様: 親ディレクトリが除外されていると ! で中身を戻せない
    let t = setup(&[(".gitignore", "data/\n!data/keep.txt\n"), ("data/keep.txt", ""), ("data/x.txt", "")]);
    assert_eq!(files(t.path(), &Default::default()), set(&[".gitignore"]));
}

#[test]
fn reinclude_with_dir_star_pattern() {
    // data/* なら data 自体は除外されないので ! で戻せる
    let t = setup(&[(".gitignore", "data/*\n!data/keep.txt\n"), ("data/keep.txt", ""), ("data/x.txt", "")]);
    assert_eq!(files(t.path(), &Default::default()), set(&[".gitignore", "data/keep.txt"]));
}

#[test]
fn anchored_pattern_only_matches_at_its_level() {
    let t = setup(&[
        (".gitignore", "/build\n"),
        ("build/out.bin", ""),
        ("lib/build/keep.txt", ""),
    ]);
    assert_eq!(files(t.path(), &Default::default()), set(&[".gitignore", "lib/build/keep.txt"]));
}

#[test]
fn pattern_with_middle_slash_is_anchored() {
    let t = setup(&[(".gitignore", "doc/tmp\n"), ("doc/tmp", ""), ("x/doc/tmp", "")]);
    assert_eq!(files(t.path(), &Default::default()), set(&[".gitignore", "x/doc/tmp"]));
}

#[test]
fn dir_only_pattern_does_not_match_file() {
    let t = setup(&[(".gitignore", "cache/\n"), ("cache", "file"), ("sub/cache/x", "")]);
    assert_eq!(files(t.path(), &Default::default()), set(&[".gitignore", "cache"]));
}

#[test]
fn double_star() {
    let t = setup(&[
        (".gitignore", "**/gen/**\na/**/b.txt\n"),
        ("gen/x", ""),
        ("p/q/gen/y", ""),
        ("a/b.txt", ""),
        ("a/x/y/b.txt", ""),
        ("a/c.txt", ""),
    ]);
    assert_eq!(files(t.path(), &Default::default()), set(&[".gitignore", "a/c.txt"]));
}

#[test]
fn nested_gitignore_is_scoped_and_overrides_parent() {
    let t = setup(&[
        (".gitignore", "*.tmp\n"),
        ("a.tmp", ""),
        ("sub/.gitignore", "*.txt\n!important.tmp\n"),
        ("sub/x.txt", ""),
        ("sub/important.tmp", ""),
        ("sub/other.tmp", ""),
        ("root.txt", ""),
    ]);
    assert_eq!(
        files(t.path(), &Default::default()),
        set(&[".gitignore", "root.txt", "sub/.gitignore", "sub/important.tmp"])
    );
}

#[test]
fn nested_gitignore_anchor_is_relative_to_its_dir() {
    let t = setup(&[
        ("sub/.gitignore", "/only_here\n"),
        ("sub/only_here", ""),
        ("sub/deeper/only_here", ""),
        ("only_here", ""),
    ]);
    assert_eq!(
        files(t.path(), &Default::default()),
        set(&["only_here", "sub/.gitignore", "sub/deeper/only_here"])
    );
}

#[test]
fn comments_blank_and_escaped() {
    let t = setup(&[
        (".gitignore", "# comment\n\n\\#hash\n\\!bang\n"),
        ("#hash", ""),
        ("!bang", ""),
        ("# comment", ""),
    ]);
    assert_eq!(files(t.path(), &Default::default()), set(&["# comment", ".gitignore"]));
}

#[test]
fn git_dir_always_excluded() {
    let t = setup(&[(".git/HEAD", ""), ("sub/.git/config", ""), ("a.txt", "")]);
    let opts = WalkOptions { includes: vec![".git".into()], ..Default::default() };
    assert_eq!(files(t.path(), &opts), set(&["a.txt"]));
}

#[test]
fn parent_gitignore_outside_root_is_not_read() {
    let t = setup(&[(".gitignore", "*.txt\n"), ("proj/a.txt", "")]);
    assert_eq!(files(&t.path().join("proj"), &Default::default()), set(&["a.txt"]));
}

#[test]
fn exclude_option() {
    let t = setup(&[(".gitignore", "*.log\n"), (".env", ""), ("a.txt", ""), ("docs/x.md", "")]);
    let opts = WalkOptions { excludes: vec![".env".into(), "docs/".into()], ..Default::default() };
    assert_eq!(files(t.path(), &opts), set(&[".gitignore", "a.txt"]));
}

#[test]
fn exclude_overrides_gitignore_whitelist() {
    let t = setup(&[(".gitignore", "*.log\n!keep.log\n"), ("keep.log", "")]);
    let opts = WalkOptions { excludes: vec!["keep.log".into()], ..Default::default() };
    assert_eq!(files(t.path(), &opts), set(&[".gitignore"]));
}

#[test]
fn include_rescues_ignored_file_and_dir() {
    let t = setup(&[
        (".gitignore", "*.env*\ndist/\nnode_modules/\n"),
        (".env", ""),
        (".env.example", ""),
        ("dist/app.js", ""),
        ("dist/sub/b.js", ""),
        ("node_modules/x/README.md", ""),
        ("node_modules/x/index.js", ""),
    ]);
    let opts = WalkOptions {
        includes: vec![".env.example".into(), "dist/".into(), "README.md".into()],
        ..Default::default()
    };
    assert_eq!(
        files(t.path(), &opts),
        set(&[".env.example", ".gitignore", "dist/app.js", "dist/sub/b.js", "node_modules/x/README.md"])
    );
}

#[test]
fn include_beats_exclude() {
    let t = setup(&[("a.txt", ""), ("b.txt", "")]);
    let opts = WalkOptions {
        excludes: vec!["*.txt".into()],
        includes: vec!["b.txt".into()],
        ..Default::default()
    };
    assert_eq!(files(t.path(), &opts), set(&["b.txt"]));
}

#[test]
fn skip_paths_are_omitted() {
    let t = setup(&[("a.txt", ""), ("out.zip", ""), ("dst/x", "")]);
    let opts = WalkOptions {
        skip_paths: vec![t.path().join("out.zip"), t.path().join("dst")],
        ..Default::default()
    };
    assert_eq!(files(t.path(), &opts), set(&["a.txt"]));
}

#[test]
fn empty_dirs_are_listed() {
    let t = setup(&[("empty/", "")]);
    let (_, r) = walk(t.path(), &Default::default()).unwrap();
    assert_eq!(r.entries.len(), 1);
    assert!(r.entries[0].is_dir);
    assert_eq!(r.entries[0].rel, "empty");
}

#[test]
fn unicode_names() {
    let t = setup(&[(".gitignore", "秘密/\n"), ("資料/報告.txt", ""), ("秘密/x.txt", "")]);
    assert_eq!(files(t.path(), &Default::default()), set(&[".gitignore", "資料/報告.txt"]));
}
