use std::collections::BTreeSet;
use std::fs;
use std::io::Read;

use smoothzipper::walker::walk;
use smoothzipper::{archive, copy};
use tempfile::TempDir;

fn setup() -> TempDir {
    let t = TempDir::new().unwrap();
    let r = t.path().join("Proj");
    fs::create_dir_all(r.join("src")).unwrap();
    fs::create_dir_all(r.join("target/debug")).unwrap();
    fs::create_dir_all(r.join("empty")).unwrap();
    fs::write(r.join(".gitignore"), "target/\n*.log\n").unwrap();
    fs::write(r.join("src/main.rs"), "fn main() {}").unwrap();
    fs::write(r.join("日本語.txt"), "こんにちは").unwrap();
    fs::write(r.join("a.log"), "x").unwrap();
    fs::write(r.join("target/debug/app"), "bin").unwrap();
    t
}

#[test]
fn zip_contains_only_non_ignored() {
    let t = setup();
    let root = t.path().join("Proj");
    let out = t.path().join("Proj.zip");
    let (_, r) = walk(&root, &Default::default()).unwrap();
    let stats = archive::create_zip(&r.entries, "Proj", &out).unwrap();
    assert_eq!(stats.files, 3);
    assert!(!archive::temp_path_for(&out).exists());

    let mut z = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
    let names: BTreeSet<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).collect();
    let expected: BTreeSet<String> = [
        "Proj/", "Proj/.gitignore", "Proj/empty/", "Proj/src/", "Proj/src/main.rs", "Proj/日本語.txt",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(names, expected);

    let mut s = String::new();
    z.by_name("Proj/日本語.txt").unwrap().read_to_string(&mut s).unwrap();
    assert_eq!(s, "こんにちは");
}

#[test]
fn copy_contains_only_non_ignored_and_keeps_mtime() {
    let t = setup();
    let root = t.path().join("Proj");
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    fs::set_times(root.join("src/main.rs"), fs::FileTimes::new().set_modified(old)).unwrap();

    let dst = t.path().join("Copy");
    let (_, r) = walk(&root, &Default::default()).unwrap();
    copy::copy_entries(&r.entries, &dst).unwrap();

    assert_eq!(fs::read_to_string(dst.join("src/main.rs")).unwrap(), "fn main() {}");
    assert_eq!(fs::read_to_string(dst.join("日本語.txt")).unwrap(), "こんにちは");
    assert!(dst.join("empty").is_dir());
    assert!(!dst.join("a.log").exists());
    assert!(!dst.join("target").exists());
    let meta = fs::metadata(dst.join("src/main.rs")).unwrap();
    assert_eq!(meta.modified().unwrap(), old);
}
